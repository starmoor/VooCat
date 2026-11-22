//! 窗后遮挡与阴影渲染：处理像素矩形清零、淡暗剪影与中性灰微光外轮廓。

use super::Canvas;

/// 窗后阴影渲染样式（零屏幕采样，保证跨深浅窗口背景均可辨识）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShadowStyle {
    /// 经典淡暗剪影：`[20, 24, 30]` @ `0.24`（默认，保持既有 44/44 视觉快照 0-diff）。
    #[default]
    Dark,
    /// 固定中性灰（`[124, 130, 140]` @ `0.30`）叠加 1px 微亮外轮廓（`[228, 232, 240]` @ `0.32`）。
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

    /// 按指定窗后阴影样式处理多个像素矩形并集（零屏幕采样，保证不重复叠加）。
    pub fn shadow_pixel_rects_with_style(
        &mut self,
        rects: &[(i32, i32, i32, i32)],
        alpha_scale: f32,
        style: ShadowStyle,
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
                let (pad_x0, pad_y0) = (min_x.saturating_sub(1), min_y.saturating_sub(1));
                let (pad_x1, pad_y1) = ((max_x + 1).min(cw as usize), (max_y + 1).min(ch as usize));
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
                let halo_scale = (0.32 * (scale / 0.30)).clamp(0.0, 1.0);
                let data = self.pixmap.data_mut();
                for row in min_y..max_y {
                    let row_start = row * stride;
                    for col in min_x..max_x {
                        if !in_rects(&clipped, col, row) {
                            continue;
                        }
                        let a = sample(col, row);
                        let i = row_start + col * 4;
                        if a > 0 {
                            let na = (f32::from(a) * scale).round().clamp(1.0, 255.0);
                            let f = na / 255.0;
                            data[i] = (124.0 * f).round() as u8;
                            data[i + 1] = (130.0 * f).round() as u8;
                            data[i + 2] = (140.0 * f).round() as u8;
                            data[i + 3] = na as u8;
                        } else if halo_scale > 0.0 {
                            let max_nb = [
                                (col > pad_x0).then(|| sample(col - 1, row)),
                                (col + 1 < pad_x1).then(|| sample(col + 1, row)),
                                (row > pad_y0).then(|| sample(col, row - 1)),
                                (row + 1 < pad_y1).then(|| sample(col, row + 1)),
                            ]
                            .into_iter()
                            .flatten()
                            .max()
                            .unwrap_or(0);
                            if max_nb >= crate::frame::HIT_ALPHA_THRESHOLD {
                                let ha = (f32::from(max_nb) * halo_scale).round().clamp(1.0, 255.0);
                                let f = ha / 255.0;
                                data[i] = (228.0 * f).round() as u8;
                                data[i + 1] = (232.0 * f).round() as u8;
                                data[i + 2] = (240.0 * f).round() as u8;
                                data[i + 3] = ha as u8;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn in_rects(clipped: &[(usize, usize, usize, usize)], col: usize, row: usize) -> bool {
    clipped
        .iter()
        .any(|&(x0, y0, x1, y1)| col >= x0 && col < x1 && row >= y0 && row < y1)
}
