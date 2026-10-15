//! Frame：一块预乘 alpha 的 RGBA 像素，内核与平台层之间搬运画面的唯一格式。

/// 点击命中测试的 alpha 门槛。描边抗锯齿产生的半透明边缘低于它，算透明。
pub const HIT_ALPHA_THRESHOLD: u8 = 24;

/// 单帧 RGBA 的非透明包围盒、四边留白与裁切诊断（按 `HIT_ALPHA_THRESHOLD` 统计）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameDiagnostics {
    /// 不透明像素外接框 `[left, top, right, bottom]`（含端点）；全透明时为 `None`。
    pub opaque_bounds: Option<[u32; 4]>,
    /// 四边留白像素 `[left, top, right, bottom]`；任一边为 0 视为触边裁切。全透明时为 `None`。
    pub margins: Option<[u32; 4]>,
    /// 四边是否触边裁切 `[left, top, right, bottom]`；全透明时全为 `false`。
    pub clipped: [bool; 4],
    /// 是否有任意一边触边裁切。
    pub is_clipped: bool,
    /// 不透明像素数（`alpha >= HIT_ALPHA_THRESHOLD`）。
    pub opaque_pixels: u64,
    /// 画布总像素数（`width * height`）。
    pub total_pixels: u64,
    /// 有效占比（`opaque_pixels / total_pixels`）；0 像素画布时为 `0.0`。
    pub fill_ratio: f64,
    /// 是否为空白帧（无不透明像素）。
    pub empty: bool,
}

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
        let [l, t, r, b] = self.diagnostics().opaque_bounds?;
        Some((
            i32::try_from(l).ok()?,
            i32::try_from(t).ok()?,
            i32::try_from(r).ok()?,
            i32::try_from(b).ok()?,
        ))
    }

    /// 单遍扫描 RGBA，统计非透明包围盒、四边留白、触边裁切与有效像素占比。
    pub fn diagnostics(&self) -> FrameDiagnostics {
        let total_pixels = u64::from(self.width) * u64::from(self.height);
        let empty = FrameDiagnostics {
            opaque_bounds: None,
            margins: None,
            clipped: [false; 4],
            is_clipped: false,
            opaque_pixels: 0,
            total_pixels,
            fill_ratio: 0.0,
            empty: true,
        };
        let Some(row_bytes) = (self.width as usize).checked_mul(4) else {
            return empty;
        };
        if row_bytes == 0 || self.height == 0 {
            return empty;
        }
        let mut bounds: Option<[u32; 4]> = None;
        let mut opaque_pixels = 0u64;
        for (yi, row) in self
            .rgba
            .chunks(row_bytes)
            .take(self.height as usize)
            .enumerate()
        {
            let Ok(y) = u32::try_from(yi) else { break };
            for (xi, px) in row.chunks_exact(4).enumerate() {
                if px[3] >= HIT_ALPHA_THRESHOLD {
                    let Ok(x) = u32::try_from(xi) else { break };
                    opaque_pixels += 1;
                    bounds = Some(match bounds {
                        None => [x, y, x, y],
                        Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x), b.max(y)],
                    });
                }
            }
        }
        let Some([l, t, r, b]) = bounds else {
            return empty;
        };
        let margins = [l, t, self.width - 1 - r, self.height - 1 - b];
        let clipped = margins.map(|m| m == 0);
        FrameDiagnostics {
            opaque_bounds: Some([l, t, r, b]),
            margins: Some(margins),
            clipped,
            is_clipped: clipped.into_iter().any(|c| c),
            opaque_pixels,
            total_pixels,
            fill_ratio: opaque_pixels as f64 / total_pixels as f64,
            empty: false,
        }
    }

    /// 在画布内侧区域按 `grid × grid` 网格稀疏采样，返回 BT.709 相对亮度（`0.0..=1.0`）的中位数。
    /// 使用中位数而非均值，避免深色窗口上的一行亮色文字把整体亮度拉偏。
    pub fn sample_median_luma(&self, grid: u32) -> Option<f32> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let n = grid.clamp(1, 16);
        let mut samples = Vec::with_capacity((n * n) as usize);
        for gy in 0..n {
            let fy = if n == 1 {
                0.5
            } else {
                0.15 + 0.70 * (gy as f32 / (n - 1) as f32)
            };
            let y = ((self.height as f32 - 1.0) * fy).round() as i32;
            for gx in 0..n {
                let fx = if n == 1 {
                    0.5
                } else {
                    0.15 + 0.70 * (gx as f32 / (n - 1) as f32)
                };
                let x = ((self.width as f32 - 1.0) * fx).round() as i32;
                if let Some([r, g, b, _]) = self.pixel(x, y) {
                    let luma =
                        (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b))
                            / 255.0;
                    samples.push(luma);
                }
            }
        }
        if samples.is_empty() {
            return None;
        }
        samples.sort_by(f32::total_cmp);
        Some(samples[samples.len() / 2])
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

    #[test]
    fn diagnostics_handles_empty_zero_and_padded_frames() {
        let zero = Frame::empty(0, 0).diagnostics();
        assert!(zero.empty && !zero.is_clipped && zero.opaque_bounds.is_none());
        assert_eq!(
            (zero.opaque_pixels, zero.total_pixels, zero.fill_ratio),
            (0, 0, 0.0)
        );

        let mut faint = Frame::empty(4, 4);
        faint.rgba[3] = HIT_ALPHA_THRESHOLD - 1;
        let fd = faint.diagnostics();
        assert!(fd.empty && fd.margins.is_none() && fd.clipped == [false; 4]);
        assert_eq!(fd.total_pixels, 16);

        let mut padded = Frame::empty(5, 4);
        for y in 1..=2 {
            for x in 1..=3 {
                padded.rgba[(y * 5 + x) * 4 + 3] = HIT_ALPHA_THRESHOLD;
            }
        }
        let pd = padded.diagnostics();
        assert!(!pd.empty && !pd.is_clipped && pd.clipped == [false; 4]);
        assert_eq!(pd.opaque_bounds, Some([1, 1, 3, 2]));
        assert_eq!(pd.margins, Some([1, 1, 1, 1]));
        assert_eq!((pd.opaque_pixels, pd.total_pixels), (6, 20));
        assert!((pd.fill_ratio - 0.3).abs() < 1e-12);
    }

    #[test]
    fn diagnostics_flags_clipped_edges_and_short_buffer() {
        let mut edge = Frame::empty(4, 3);
        edge.rgba[3] = 255;
        edge.rgba[(2 * 4 + 2) * 4 + 3] = 255;
        let ed = edge.diagnostics();
        assert_eq!(ed.opaque_bounds, Some([0, 0, 2, 2]));
        assert_eq!(ed.margins, Some([0, 0, 1, 0]));
        assert_eq!(ed.clipped, [true, true, false, true]);
        assert!(ed.is_clipped);

        let short = Frame {
            width: 3,
            height: 2,
            rgba: vec![0, 0, 0, 255],
        };
        let sd = short.diagnostics();
        assert_eq!(sd.opaque_bounds, Some([0, 0, 0, 0]));
        assert_eq!(sd.opaque_pixels, 1);
        assert_eq!(sd.total_pixels, 6);
    }

    #[test]
    fn sample_median_luma_ignores_sparse_bright_outlier() {
        assert_eq!(Frame::empty(0, 0).sample_median_luma(5), None);
        let mut dark = Frame::empty(20, 20);
        for px in dark.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&[20, 20, 20, 255]);
        }
        // 放置一行极亮像素，中位数仍应保持深色。
        for x in 0..20 {
            let i = (10 * 20 + x) * 4;
            dark.rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
        let luma = dark.sample_median_luma(5).unwrap();
        assert!((luma - 20.0 / 255.0).abs() < 1e-3, "luma={luma}");
    }
}
