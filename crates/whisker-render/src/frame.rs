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

    /// 编码为 PNG 字节流（`tiny_skia::Pixmap::encode_png` 内部会自动还原普通 alpha），供截图与命令行导出使用。
    pub fn encode_png(&self) -> std::io::Result<Vec<u8>> {
        let size = tiny_skia::IntSize::from_wh(self.width, self.height)
            .ok_or_else(|| std::io::Error::other("画面尺寸非法"))?;
        let pixmap = tiny_skia::Pixmap::from_vec(self.rgba.clone(), size)
            .ok_or_else(|| std::io::Error::other("画面尺寸非法"))?;
        pixmap
            .encode_png()
            .map_err(|e| std::io::Error::other(format!("PNG 编码失败：{e}")))
    }
}

/// 深夜护眼月光柔化后处理（ID-72）：仅对 `alpha > 0` 的非透明像素做克制暖月光降刺眼处理。
///
/// - `strength` 为非有限值或 `<= 0.0` 时严格 no-op（逐字节 0-diff）；
/// - 透明背景像素（`alpha == 0`）绝不改动；
/// - 保持预乘 alpha 约束（`r, g, b <= alpha`），避免溢出或白边。
pub fn apply_moonlight_tint(frame: &mut Frame, strength: f32) {
    if !strength.is_finite() || strength <= 0.0 {
        return;
    }
    let s = strength.clamp(0.0, 1.0);
    let rf = 1.0 - 0.16 * s;
    let gf = 1.0 - 0.13 * s;
    let bf = 1.0 - 0.04 * s;
    for px in frame.rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let max_c = a as f32;
        px[0] = ((px[0] as f32) * rf).round().clamp(0.0, max_c) as u8;
        px[1] = ((px[1] as f32) * gf).round().clamp(0.0, max_c) as u8;
        px[2] = ((px[2] as f32) * bf).round().clamp(0.0, max_c) as u8;
    }
}

#[cfg(test)]
mod tests;
