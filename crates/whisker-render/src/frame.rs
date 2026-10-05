//! Frame：一块预乘 alpha 的 RGBA 像素，内核与平台层之间搬运画面的唯一格式。

/// 点击命中测试的 alpha 门槛。描边抗锯齿产生的半透明边缘低于它，算透明。
pub const HIT_ALPHA_THRESHOLD: u8 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// 预乘 alpha 的 RGBA，tiny-skia 的内存布局，行优先。
    pub rgba: Vec<u8>,
}

impl Frame {
    pub fn empty(width: u32, height: u32) -> Frame {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .expect("Frame 像素字节数溢出");
        Frame {
            width,
            height,
            rgba: vec![0; len],
        }
    }

    pub fn from_pixmap(pixmap: tiny_skia::Pixmap) -> Frame {
        Frame {
            width: pixmap.width(),
            height: pixmap.height(),
            rgba: pixmap.take(),
        }
    }

    pub fn pixel(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return None;
        }
        let i = (y as usize)
            .checked_mul(self.width as usize)?
            .checked_add(x as usize)?
            .checked_mul(4)?;
        let slice = self.rgba.get(i..i + 4)?;
        Some([slice[0], slice[1], slice[2], slice[3]])
    }

    /// 这个点是否算落在猫身上。
    pub fn is_opaque_at(&self, x: i32, y: i32) -> bool {
        self.pixel(x, y)
            .is_some_and(|p| p[3] >= HIT_ALPHA_THRESHOLD)
    }

    /// 拷成 Windows 分层窗口要的预乘 BGRA，返回实际写了多少字节。
    /// `dst` 正常应该正好是 `width * height * 4`；放不下整帧时只拷放得下的整像素，调用方拿返回值对账。
    pub fn copy_as_bgra(&self, dst: &mut [u8]) -> usize {
        let pixels = dst.len().min(self.rgba.len()) / 4;
        let (src, dst) = (&self.rgba[..pixels * 4], &mut dst[..pixels * 4]);
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        pixels * 4
    }

    /// 不透明像素的外接框，左上角与右下角都含在内。全透明时返回 None。
    pub fn opaque_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let row_bytes = (self.width as usize).checked_mul(4)?;
        if row_bytes == 0 || self.height == 0 {
            return None;
        }
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        for (yi, row) in self
            .rgba
            .chunks(row_bytes)
            .take(self.height as usize)
            .enumerate()
        {
            let Ok(y) = i32::try_from(yi) else { break };
            for (xi, px) in row.chunks_exact(4).enumerate() {
                if px[3] >= HIT_ALPHA_THRESHOLD {
                    let Ok(x) = i32::try_from(xi) else { break };
                    bounds = Some(match bounds {
                        None => (x, y, x, y),
                        Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
                    });
                }
            }
        }
        bounds
    }

    /// 还原普通 alpha 并编码为 PNG 字节流，供截图与命令行导出使用。
    pub fn encode_png(&self) -> std::io::Result<Vec<u8>> {
        let size = tiny_skia::IntSize::from_wh(self.width, self.height)
            .ok_or_else(|| std::io::Error::other("画面尺寸非法"))?;
        let pixmap = tiny_skia::Pixmap::from_vec(self.rgba.clone(), size)
            .ok_or_else(|| std::io::Error::other("画面尺寸非法"))?;
        let straight = pixmap.take_demultiplied();
        let pixmap = tiny_skia::Pixmap::from_vec(straight, size)
            .ok_or_else(|| std::io::Error::other("画面还原失败"))?;
        pixmap
            .encode_png()
            .map_err(|e| std::io::Error::other(format!("PNG 编码失败：{e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_swaps_red_and_blue() {
        let f = Frame {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 4],
        };
        let mut dst = [0u8; 4];
        assert_eq!(f.copy_as_bgra(&mut dst), 4);
        assert_eq!(dst, [3, 2, 1, 4]);
    }

    #[test]
    fn short_dst_copies_whole_pixels_and_reports_it() {
        let f = Frame {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        // 放不下一个半像素：只写第一个，返回值是真正写了的字节数。
        let mut dst = [0u8; 6];
        assert_eq!(f.copy_as_bgra(&mut dst), 4);
        assert_eq!(dst, [3, 2, 1, 4, 0, 0]);
        // 比帧长时多出来的不动。
        let mut long = [9u8; 12];
        assert_eq!(f.copy_as_bgra(&mut long), 8);
        assert_eq!(long, [3, 2, 1, 4, 7, 6, 5, 8, 9, 9, 9, 9]);
    }

    #[test]
    fn hit_test_respects_bounds_and_alpha() {
        let mut f = Frame::empty(2, 1);
        f.rgba[3] = 200;
        f.rgba[7] = 10;
        assert!(f.is_opaque_at(0, 0));
        assert!(!f.is_opaque_at(1, 0));
        assert!(!f.is_opaque_at(2, 0));
        assert!(!f.is_opaque_at(-1, 0));
    }

    #[test]
    fn opaque_bounds_skips_faint_pixels() {
        let mut f = Frame::empty(4, 3);
        f.rgba[(4 + 2) * 4 + 3] = 255;
        f.rgba[(2 * 4 + 3) * 4 + 3] = 255;
        f.rgba[3] = 20;
        assert_eq!(f.opaque_bounds(), Some((2, 1, 3, 2)));
        assert_eq!(Frame::empty(3, 3).opaque_bounds(), None);
        // 外部构造的短缓冲不能触发越界 panic。
        let short = Frame {
            width: 4,
            height: 4,
            rgba: vec![0, 0, 0, 255],
        };
        assert_eq!(short.pixel(0, 0), Some([0, 0, 0, 255]));
        assert_eq!(short.pixel(3, 3), None);
        assert_eq!(short.opaque_bounds(), Some((0, 0, 0, 0)));
    }
}
