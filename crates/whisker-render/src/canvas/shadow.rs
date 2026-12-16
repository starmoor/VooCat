//! 窗后遮挡与阴影渲染：处理像素矩形清零、淡暗剪影与「深体浅边」双层高对比轮廓。

use super::Canvas;

/// `NeutralHalo` 深色半透明主体的基准不透明度（接近 `Dark` 的 `0.24`，便于在浅色窗口上清晰可见）。
const NEUTRAL_HALO_BASE_ALPHA: f32 = 0.26;
/// `NeutralHalo` 浅色外描边在基准不透明度下的不透明度（确保在深色窗口/终端上边缘利落可见）。
const NEUTRAL_HALO_RIM_ALPHA: f32 = 0.32;
/// 浅色外描边按 DPI 缩放后的最大物理像素半径上限，避免极端缩放下邻域扫描过重。
const MAX_HALO_RADIUS_PX: usize = 4;

/// 窗后阴影渲染样式（零屏幕采样，保证跨深浅窗口背景均可辨识）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShadowStyle {
    /// 经典淡暗剪影：`[20, 24, 30]` @ `0.24`（默认，保持既有 44/44 视觉快照 0-diff）。
    #[default]
    Dark,
    /// 「深体浅边」双层效果：深色半透明主体（`[24, 28, 36]` @ `0.26`）叠加按 DPI 缩放的浅色外描边（约 `1` 逻辑像素，`[236, 240, 248]` @ `0.32`）。
    NeutralHalo,
}

impl Canvas {
    /// 将给定像素矩形与画布的交集区域清零为全透明（用于窗后探头遮挡躯干）。
    pub fn clear_pixel_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (cw, ch) = self.pixel_size();
        let x0 = i64::from(x).clamp(0, i64::from(cw)) as usize;
        let y0 = i64::from(y).clamp(0, i64::from(ch)) as usize;
        let x1 = (i64::from(x) + i64::from(w)).clamp(0, i64::from(cw)) as usize;
        let y1 = (i64::from(y) + i64::from(h)).clamp(0, i64::from(ch)) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = cw as usize * 4;
        let row_bytes = (x1 - x0) * 4;
        let data = self.pixmap.data_mut();
        for row in y0..y1 {
            let start = row * stride + x0 * 4;
            data[start..start + row_bytes].fill(0);
        }
    }

    /// 将给定像素矩形内非透明像素替换为淡暗剪影（预乘 RGBA，用于窗后阴影穿行）。
    pub fn shadow_pixel_rect(&mut self, x: i32, y: i32, w: i32, h: i32, alpha_scale: f32) {
        self.shadow_pixel_rects(&[(x, y, w, h)], alpha_scale);
    }

    /// 将多个像素矩形并集内的非透明像素一次替换为固定淡暗剪影，避免重叠窗口区域被重复压暗。
    pub fn shadow_pixel_rects(&mut self, rects: &[(i32, i32, i32, i32)], alpha_scale: f32) {
        self.shadow_pixel_rects_with_style(rects, alpha_scale, ShadowStyle::Dark);
    }

    /// 按指定窗后阴影样式处理多个像素矩形并集（零屏幕采样，自动沿用画布当前 `scale`）。
    pub fn shadow_pixel_rects_with_style(
        &mut self,
        rects: &[(i32, i32, i32, i32)],
        alpha_scale: f32,
        style: ShadowStyle,
    ) {
        let dpi_scale = self.scale();
        self.shadow_pixel_rects_with_style_and_scale(rects, alpha_scale, style, dpi_scale);
    }

    /// 按指定窗后阴影样式与显式 DPI 缩放因子处理多个像素矩形并集（避免高 DPI 下浅色外描边被压细）。
    pub fn shadow_pixel_rects_with_style_and_scale(
        &mut self,
        rects: &[(i32, i32, i32, i32)],
        alpha_scale: f32,
        style: ShadowStyle,
        dpi_scale: f32,
    ) {
        if rects.is_empty() || !alpha_scale.is_finite() {
            return;
        }
        let scale = alpha_scale.clamp(0.0, 1.0);
        if scale <= 0.0 {
            for &(x, y, w, h) in rects {
                self.clear_pixel_rect(x, y, w, h);
            }
            return;
        }
        let (cw, ch) = self.pixel_size();
        let (cw_i64, ch_i64) = (i64::from(cw), i64::from(ch));
        let clipped: Vec<(usize, usize, usize, usize)> = rects
            .iter()
            .filter_map(|&(x, y, w, h)| {
                if w <= 0 || h <= 0 {
                    return None;
                }
                let x0 = i64::from(x).clamp(0, cw_i64) as usize;
                let y0 = i64::from(y).clamp(0, ch_i64) as usize;
                let x1 = (i64::from(x) + i64::from(w)).clamp(0, cw_i64) as usize;
                let y1 = (i64::from(y) + i64::from(h)).clamp(0, ch_i64) as usize;
                (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
            })
            .collect();
        if clipped.is_empty() {
            return;
        }
        let min_x = clipped.iter().map(|r| r.0).min().unwrap_or(0);
        let min_y = clipped.iter().map(|r| r.1).min().unwrap_or(0);
        let max_x = clipped.iter().map(|r| r.2).max().unwrap_or(0);
        let max_y = clipped.iter().map(|r| r.3).max().unwrap_or(0);
        let stride = cw as usize * 4;
        match style {
            ShadowStyle::Dark => {
                let data = self.pixmap.data_mut();
                for row in min_y..max_y {
                    let row_start = row * stride;
                    for col in min_x..max_x {
                        if !in_rects(&clipped, col, row) {
                            continue;
                        }
                        let i = row_start + col * 4;
                        let a = data[i + 3];
                        if a == 0 {
                            continue;
                        }
                        let na = (f32::from(a) * scale).round().clamp(1.0, 255.0);
                        let factor = na / 255.0;
                        data[i] = (20.0 * factor).round() as u8;
                        data[i + 1] = (24.0 * factor).round() as u8;
                        data[i + 2] = (30.0 * factor).round() as u8;
                        data[i + 3] = na as u8;
                    }
                }
            }
            ShadowStyle::NeutralHalo => {
                let radius = halo_radius_px(dpi_scale);
                let (pad_x0, pad_y0) = (min_x.saturating_sub(radius), min_y.saturating_sub(radius));
                let (pad_x1, pad_y1) = (
                    max_x.saturating_add(radius).min(cw as usize),
                    max_y.saturating_add(radius).min(ch as usize),
                );
                let (snap_w, snap_h) = (pad_x1 - pad_x0, pad_y1 - pad_y0);
                let mut orig_alpha = vec![0u8; snap_w * snap_h];
                {
                    let src = self.pixmap.data();
                    for sy in 0..snap_h {
                        let row_off = (pad_y0 + sy) * stride;
                        for sx in 0..snap_w {
                            orig_alpha[sy * snap_w + sx] = src[row_off + (pad_x0 + sx) * 4 + 3];
                        }
                    }
                }
                let sample = |x: usize, y: usize| orig_alpha[(y - pad_y0) * snap_w + (x - pad_x0)];
                let halo_scale =
                    (NEUTRAL_HALO_RIM_ALPHA * (scale / NEUTRAL_HALO_BASE_ALPHA)).clamp(0.0, 1.0);
                let r_i = radius as isize;
                let r_sq = r_i * r_i;
                let data = self.pixmap.data_mut();
                for row in min_y..max_y {
                    let row_start = row * stride;
                    for col in min_x..max_x {
                        if !in_rects(&clipped, col, row) {
                            continue;
                        }
                        let a = sample(col, row);
                        let i = row_start + col * 4;
                        if a >= crate::frame::HIT_ALPHA_THRESHOLD {
                            write_premul(&mut data[i..i + 4], [24.0, 28.0, 36.0], a, scale);
                            continue;
                        }
                        let max_nb = if halo_scale > 0.0 {
                            max_neighbor_alpha(
                                col, row, pad_x0, pad_y0, pad_x1, pad_y1, r_i, r_sq, &sample,
                            )
                        } else {
                            0
                        };
                        if max_nb >= crate::frame::HIT_ALPHA_THRESHOLD {
                            write_premul(
                                &mut data[i..i + 4],
                                [236.0, 240.0, 248.0],
                                max_nb,
                                halo_scale,
                            );
                        } else if a > 0 {
                            write_premul(&mut data[i..i + 4], [24.0, 28.0, 36.0], a, scale);
                        }
                    }
                }
            }
        }
    }
}

/// 将约 `1` 逻辑像素的浅色外描边宽度按 DPI 缩放换算为物理像素半径（至少 `1` px）。
pub(crate) fn halo_radius_px(dpi_scale: f32) -> usize {
    if dpi_scale.is_finite() && dpi_scale > 0.0 {
        dpi_scale.round().clamp(1.0, MAX_HALO_RADIUS_PX as f32) as usize
    } else {
        1
    }
}

#[allow(clippy::too_many_arguments)]
fn max_neighbor_alpha(
    col: usize,
    row: usize,
    pad_x0: usize,
    pad_y0: usize,
    pad_x1: usize,
    pad_y1: usize,
    r_i: isize,
    r_sq: isize,
    sample: &impl Fn(usize, usize) -> u8,
) -> u8 {
    let mut best = 0u8;
    for dy in -r_i..=r_i {
        let ny_i = row as isize + dy;
        if ny_i < pad_y0 as isize || ny_i >= pad_y1 as isize {
            continue;
        }
        let ny = ny_i as usize;
        let dy_sq = dy * dy;
        for dx in -r_i..=r_i {
            let d_sq = dx * dx + dy_sq;
            if d_sq == 0 || d_sq > r_sq {
                continue;
            }
            let nx_i = col as isize + dx;
            if nx_i < pad_x0 as isize || nx_i >= pad_x1 as isize {
                continue;
            }
            let v = sample(nx_i as usize, ny);
            if v > best {
                best = v;
                if best == 255 {
                    return 255;
                }
            }
        }
    }
    best
}

fn write_premul(dst: &mut [u8], rgb: [f32; 3], src_alpha: u8, alpha_scale: f32) {
    let na = (f32::from(src_alpha) * alpha_scale)
        .round()
        .clamp(1.0, 255.0);
    let factor = na / 255.0;
    dst[0] = (rgb[0] * factor).round() as u8;
    dst[1] = (rgb[1] * factor).round() as u8;
    dst[2] = (rgb[2] * factor).round() as u8;
    dst[3] = na as u8;
}

fn in_rects(clipped: &[(usize, usize, usize, usize)], col: usize, row: usize) -> bool {
    clipped
        .iter()
        .any(|&(x0, y0, x1, y1)| col >= x0 && col < x1 && row >= y0 && row < y1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_dot_canvas(size: u32, scale: f32, x0: usize, y0: usize, side: usize) -> Canvas {
        let mut cv = Canvas::new_pixels(size, size, scale).unwrap();
        let data = cv.pixmap.data_mut();
        for y in y0..y0 + side {
            for x in x0..x0 + side {
                let i = (y * size as usize + x) * 4;
                data[i..i + 4].copy_from_slice(&[240, 160, 40, 255]);
            }
        }
        cv
    }

    #[test]
    fn halo_radius_scales_with_dpi_and_guards_invalid_values() {
        assert_eq!(halo_radius_px(1.0), 1);
        assert_eq!(halo_radius_px(1.25), 1);
        assert_eq!(halo_radius_px(1.5), 2);
        assert_eq!(halo_radius_px(2.0), 2);
        assert_eq!(halo_radius_px(3.0), 3);
        assert_eq!(halo_radius_px(10.0), MAX_HALO_RADIUS_PX);
        assert_eq!(halo_radius_px(0.0), 1);
        assert_eq!(halo_radius_px(-2.0), 1);
        assert_eq!(halo_radius_px(f32::NAN), 1);
        assert_eq!(halo_radius_px(f32::INFINITY), 1);
    }

    #[test]
    fn neutral_halo_dark_body_and_dpi_scaled_rim() {
        // 1x：外描边宽度为 1 物理像素（距中心块 1px 亮、2px 透明）。
        let mut cv1 = make_dot_canvas(11, 1.0, 4, 4, 3);
        cv1.shadow_pixel_rects_with_style_and_scale(
            &[(0, 0, 11, 11)],
            NEUTRAL_HALO_BASE_ALPHA,
            ShadowStyle::NeutralHalo,
            1.0,
        );
        let f1 = cv1.into_frame();
        assert_eq!(f1.pixel(5, 5), Some([6, 7, 9, 66]), "深色主体应接近 Dark");
        assert!(f1.pixel(3, 5).unwrap()[3] > 0, "1x 距边 1px 应有浅色描边");
        assert_eq!(f1.pixel(2, 5).unwrap()[3], 0, "1x 距边 2px 不应有描边");

        // 2x：外描边宽度为 2 物理像素（距中心块 1px 与 2px 均亮、3px 透明）。
        let mut cv2 = make_dot_canvas(11, 2.0, 4, 4, 3);
        cv2.shadow_pixel_rects_with_style_and_scale(
            &[(0, 0, 11, 11)],
            NEUTRAL_HALO_BASE_ALPHA,
            ShadowStyle::NeutralHalo,
            2.0,
        );
        let f2 = cv2.into_frame();
        assert!(f2.pixel(3, 5).unwrap()[3] > 0, "2x 距边 1px 应有浅色描边");
        assert!(f2.pixel(2, 5).unwrap()[3] > 0, "2x 距边 2px 应有浅色描边");
        assert_eq!(f2.pixel(1, 5).unwrap()[3], 0, "2x 距边 3px 不应有描边");
        // 深体浅边：描边明显亮于深色主体。
        let body = f2.pixel(5, 5).unwrap();
        let rim = f2.pixel(2, 5).unwrap();
        assert!(rim[0] > body[0] * 4 && rim[1] > body[1] * 4 && rim[2] > body[2] * 4);
    }

    #[test]
    fn dark_style_is_invariant_across_dpi_scale() {
        let mut a = make_dot_canvas(9, 1.0, 3, 3, 3);
        a.shadow_pixel_rects(&[(0, 0, 9, 9)], 0.24);
        let mut b = make_dot_canvas(9, 2.5, 3, 3, 3);
        b.shadow_pixel_rects_with_style_and_scale(&[(0, 0, 9, 9)], 0.24, ShadowStyle::Dark, 2.5);
        assert_eq!(a.into_frame().rgba, b.into_frame().rgba);
    }
}
