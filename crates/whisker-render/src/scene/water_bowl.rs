//! 桌面小水碗视觉原语（ID-68）：陶瓷碗身、清透水面同心涟漪、舔水轻溅水珠与称赞星光微粒。

use std::f32::consts::PI;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

/// 水碗逻辑坐标相对猫画布中心基准的水平最大安全偏移。
const MAX_OFFSET_X: f32 = 52.0;
/// 水碗逻辑坐标相对猫画布基准的垂直安全偏移范围。
const MIN_OFFSET_Y: f32 = -24.0;
const MAX_OFFSET_Y: f32 = 14.0;
/// `192×192` 猫画布内水碗默认基准中心点（位于猫前爪地面高度）。
const BASE_CENTER: (f32, f32) = (96.0, 152.0);
/// 水碗逻辑画布边界夹紧范围，确保 1x/2x 下均不触发边缘裁切。
const SAFE_CX_RANGE: (f32, f32) = (38.0, 154.0);
const SAFE_CY_RANGE: (f32, f32) = (126.0, 166.0);

/// 水碗陪伴互动的视觉阶段，与内核 `WaterBowlPhase` 非隐藏态一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterBowlVisualPhase {
    /// 刚放好小水碗，水面平静微光。
    Approaching,
    /// 小猫低头舔水，水面同心涟漪与轻溅水珠活跃。
    Lapping,
    /// 喝水完成轻声称赞，水面渐平并浮起克制的晶莹星点水珠。
    Praising,
}

/// 整窗场景内叠加的桌面小水碗渲染参数（坐标相对 `192×192` 猫画布基准点）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterBowlOverlay {
    /// 水碗相对猫脚底中心基准点的逻辑偏移（像素）。
    pub offset_px: (f32, f32),
    /// 水面同心波纹相位 `0.0..=1.0`。
    pub ripple_phase: f32,
    /// 当前喝水陪伴视觉阶段。
    pub phase: WaterBowlVisualPhase,
    /// 整体可见强度 `0.0..=1.0`（`<= 0.005` 时跳过绘制）。
    pub intensity: f32,
}

impl WaterBowlOverlay {
    /// 构造默认满强度的桌面小水碗叠加参数。
    pub fn new(phase: WaterBowlVisualPhase, offset_px: (f32, f32), ripple_phase: f32) -> Self {
        Self {
            offset_px,
            ripple_phase,
            phase,
            intensity: 1.0,
        }
    }

    /// 调整整体可见强度（用于淡入/淡出或柔化展示）。
    pub fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 在 `cv` 上按 `origin`（通常为 `(0.0, CAT_TOP)`）绘制桌面小水碗。
/// 若参数非法（NaN/无穷）或强度过低则跳过绘制并返回 `false`。
pub fn draw_water_bowl(cv: &mut Canvas, overlay: WaterBowlOverlay, origin: (f32, f32)) -> bool {
    if !overlay.offset_px.0.is_finite()
        || !overlay.offset_px.1.is_finite()
        || !overlay.ripple_phase.is_finite()
        || !overlay.intensity.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
    {
        return false;
    }
    let intensity = overlay.intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return false;
    }

    let dx = overlay.offset_px.0.clamp(-MAX_OFFSET_X, MAX_OFFSET_X);
    let dy = overlay.offset_px.1.clamp(MIN_OFFSET_Y, MAX_OFFSET_Y);
    let cx = (BASE_CENTER.0 + dx).clamp(SAFE_CX_RANGE.0, SAFE_CX_RANGE.1);
    let cy = (BASE_CENTER.1 + dy).clamp(SAFE_CY_RANGE.0, SAFE_CY_RANGE.1);
    let ripple = overlay.ripple_phase.rem_euclid(1.0);
    let t = Transform::from_translate(origin.0, origin.1);

    draw_ground_shadow(cv, cx, cy, intensity, t);
    draw_ceramic_body(cv, cx, cy, intensity, t);
    draw_water_surface(cv, cx, cy, overlay.phase, ripple, intensity, t);
    match overlay.phase {
        WaterBowlVisualPhase::Approaching => {}
        WaterBowlVisualPhase::Lapping => draw_lapping_splashes(cv, cx, cy, ripple, intensity, t),
        WaterBowlVisualPhase::Praising => draw_praising_sparkles(cv, cx, cy, ripple, intensity, t),
    }
    true
}

fn rgba(hex: u32, alpha: f32) -> Color {
    let r = ((hex >> 16) & 0xFF) as u8;
    let g = ((hex >> 8) & 0xFF) as u8;
    let b = (hex & 0xFF) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(r, g, b, a)
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Option<tiny_skia::Path> {
    canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry)
}

fn draw_ground_shadow(cv: &mut Canvas, cx: f32, cy: f32, intensity: f32, t: Transform) {
    if let Some(outer) = ellipse(cx, cy + 12.8, 22.8, 5.2) {
        cv.fill(&outer, rgba(0x3B_48_56, 0.14 * intensity), t);
    }
    if let Some(inner) = ellipse(cx, cy + 12.6, 17.5, 3.6) {
        cv.fill(&inner, rgba(0x30_3C_4A, 0.14 * intensity), t);
    }
}

fn draw_ceramic_body(cv: &mut Canvas, cx: f32, cy: f32, intensity: f32, t: Transform) {
    let outline = rgba(0x47_56_66, 0.92 * intensity);

    // 陶瓷碗身外轮廓：圆润微收底造型
    let mut body = PathBuilder::new();
    body.move_to(cx - 20.5, cy + 0.5);
    body.cubic_to(cx - 20.0, cy + 10.6, cx - 12.8, cy + 14.6, cx, cy + 14.6);
    body.cubic_to(
        cx + 12.8,
        cy + 14.6,
        cx + 20.0,
        cy + 10.6,
        cx + 20.5,
        cy + 0.5,
    );
    body.close();
    if let Some(body_path) = body.finish() {
        cv.fill(&body_path, rgba(0xD8_E5_EE, 0.98 * intensity), t);

        // 碗腹下缘柔冷釉面阴影与左侧高光带
        cv.clipped(&body_path, t, |sub| {
            if let Some(shade) = ellipse(cx + 5.0, cy + 13.5, 22.0, 7.2) {
                sub.fill(
                    &shade,
                    rgba(0xB9_CC_DA, 0.62 * intensity),
                    Transform::identity(),
                );
            }
            if let Some(band) = ellipse(cx, cy + 10.8, 22.5, 4.2) {
                sub.stroke(
                    &band,
                    rgba(0x9A_B6_C9, 0.42 * intensity),
                    1.2,
                    Transform::identity(),
                );
            }
            if let Some(glaze) = ellipse(cx - 10.8, cy + 6.4, 4.2, 6.2) {
                sub.fill(
                    &glaze,
                    rgba(0xF6_FB_FE, 0.55 * intensity),
                    canvas::rotate_about((cx - 10.8, cy + 6.4), -18.0),
                );
            }
        });

        cv.stroke(&body_path, outline, 1.7, t);
    }

    // 暖米白瓷釉碗沿 + 内壁浅阴影
    if let Some(rim) = ellipse(cx, cy, 20.8, 6.8) {
        cv.outlined(&rim, rgba(0xF6_F4_EE, 0.98 * intensity), outline, 1.6, t);
    }
    if let Some(inner_wall) = ellipse(cx, cy + 0.5, 17.4, 5.1) {
        cv.fill(&inner_wall, rgba(0xBD_CE_DA, 0.92 * intensity), t);
    }
}

fn draw_water_surface(
    cv: &mut Canvas,
    cx: f32,
    cy: f32,
    phase: WaterBowlVisualPhase,
    ripple: f32,
    intensity: f32,
    t: Transform,
) {
    let Some(water) = ellipse(cx, cy + 1.4, 16.0, 4.3) else {
        return;
    };
    cv.fill(&water, rgba(0xA6_DE_F0, 0.90 * intensity), t);

    cv.clipped(&water, t, |sub| {
        // 水底浅天蓝纵深层次
        if let Some(deep) = ellipse(cx, cy + 2.8, 15.2, 3.8) {
            sub.fill(
                &deep,
                rgba(0x7E_C7_E2, 0.48 * intensity),
                Transform::identity(),
            );
        }
        // 左上清透反光弧
        if let Some(glint) = ellipse(cx - 6.2, cy + 0.3, 5.6, 1.45) {
            sub.fill(
                &glint,
                rgba(0xEC_FB_FF, 0.72 * intensity),
                canvas::rotate_about((cx - 6.2, cy + 0.3), -8.0),
            );
        }

        // 同心波纹：舔水时双环活跃扩散，其余阶段保留一圈轻盈微澜
        let ring_specs: &[(f32, f32)] = match phase {
            WaterBowlVisualPhase::Lapping => {
                &[(ripple, 0.78), ((ripple + 0.5).rem_euclid(1.0), 0.62)]
            }
            WaterBowlVisualPhase::Approaching => &[(0.32 + 0.14 * (ripple * PI).sin(), 0.36)],
            WaterBowlVisualPhase::Praising => &[((ripple * 0.6 + 0.25).rem_euclid(1.0), 0.44)],
        };
        for &(p, weight) in ring_specs {
            let expand = 0.22 + 0.68 * p;
            let fade = (1.0 - p).clamp(0.0, 1.0).powf(0.8);
            let alpha = weight * (0.28 + 0.72 * fade) * intensity;
            if alpha <= 0.02 {
                continue;
            }
            if let Some(ring) = ellipse(cx + 0.8, cy + 1.4, 14.0 * expand, 3.6 * expand) {
                sub.stroke(&ring, rgba(0xF3_FC_FF, alpha), 1.05, Transform::identity());
            }
        }
    });

    // 水面边缘极细亮线，增强清澈感
    cv.stroke(&water, rgba(0x6E_B4_CE, 0.55 * intensity), 0.85, t);
}

fn draw_lapping_splashes(
    cv: &mut Canvas,
    cx: f32,
    cy: f32,
    ripple: f32,
    intensity: f32,
    t: Transform,
) {
    // 3 颗克制小水珠沿碗沿微跃，相位驱动弧高与淡出
    let droplets: [(f32, f32, f32, f32); 3] = [
        (-8.5, 0.0, -5.2, 2.1),
        (7.2, 0.33, 5.8, 1.85),
        (0.8, 0.66, 2.0, 1.55),
    ];
    for (base_dx, phase_offset, drift_x, radius) in droplets {
        let p = (ripple + phase_offset).rem_euclid(1.0);
        let arc = (p * PI).sin();
        if arc <= 0.08 {
            continue;
        }
        let x = cx + base_dx + drift_x * p;
        let y = cy - 2.2 - 11.5 * arc;
        let alpha = (0.35 + 0.65 * arc) * intensity;
        let r = radius * (0.75 + 0.25 * arc);
        if let Some(drop) = PathBuilder::from_circle(x, y, r) {
            cv.fill(&drop, rgba(0xB8_EB_FA, 0.86 * alpha), t);
            cv.stroke(&drop, rgba(0x5B_9F_BC, 0.65 * alpha), 0.7, t);
        }
        if let Some(dot) =
            PathBuilder::from_circle(x - r * 0.28, y - r * 0.28, (r * 0.38).max(0.45))
        {
            cv.fill(&dot, rgba(0xFF_FF_FF, 0.88 * alpha), t);
        }
    }
}

fn draw_praising_sparkles(
    cv: &mut Canvas,
    cx: f32,
    cy: f32,
    ripple: f32,
    intensity: f32,
    t: Transform,
) {
    // 称赞阶段：3 枚克制的晶莹四角水光星点漂浮于碗面上方
    let specs: [(f32, f32, f32, f32, u32); 3] = [
        (-11.5, -10.5, 3.6, 0.0, 0xE6_F9_FF),
        (10.8, -13.0, 4.1, 0.35, 0xFF_FA_E8),
        (1.5, -17.5, 2.9, 0.70, 0xD2_F2_FF),
    ];
    for (dx, dy, size, offset, hex) in specs {
        let p = (ripple + offset).rem_euclid(1.0);
        let pulse = 0.62 + 0.38 * (p * PI).sin();
        let x = cx + dx;
        let y = cy + dy - 2.2 * p;
        let r = size * pulse;
        let inner = r * 0.30;
        let mut star = PathBuilder::new();
        star.move_to(x, y - r);
        star.line_to(x + inner, y - inner);
        star.line_to(x + r, y);
        star.line_to(x + inner, y + inner);
        star.line_to(x, y + r);
        star.line_to(x - inner, y + inner);
        star.line_to(x - r, y);
        star.line_to(x - inner, y - inner);
        star.close();
        if let Some(path) = star.finish() {
            let a = (0.55 + 0.40 * pulse) * intensity;
            cv.fill(&path, rgba(hex, a), t);
            cv.stroke(&path, rgba(0x6D_A9_C4, 0.55 * a), 0.65, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_opaque(rgba: &[u8]) -> usize {
        rgba.chunks_exact(4).filter(|px| px[3] > 0).count()
    }

    #[test]
    fn guards_invalid_or_silent_inputs_with_zero_pixels() {
        for bad in [
            WaterBowlOverlay::new(WaterBowlVisualPhase::Lapping, (f32::NAN, 0.0), 0.3),
            WaterBowlOverlay::new(WaterBowlVisualPhase::Lapping, (0.0, f32::INFINITY), 0.3),
            WaterBowlOverlay::new(WaterBowlVisualPhase::Lapping, (38.0, 0.0), f32::NAN),
            WaterBowlOverlay::new(WaterBowlVisualPhase::Approaching, (38.0, 0.0), 0.2)
                .with_intensity(0.0),
            WaterBowlOverlay::new(WaterBowlVisualPhase::Praising, (38.0, 0.0), 0.2)
                .with_intensity(f32::NAN),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_water_bowl(&mut cv, bad, (0.0, 0.0)));
            let frame = cv.into_frame();
            assert_eq!(count_opaque(&frame.rgba), 0);
        }
    }

    #[test]
    fn renders_all_phases_unclipped_and_preserves_transparent_background() {
        for phase in [
            WaterBowlVisualPhase::Approaching,
            WaterBowlVisualPhase::Lapping,
            WaterBowlVisualPhase::Praising,
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            let ov = WaterBowlOverlay::new(phase, (38.0, 0.0), 0.35);
            assert!(draw_water_bowl(&mut cv, ov, (0.0, 0.0)));
            let frame = cv.into_frame();
            let diag = frame.diagnostics();
            assert!(diag.opaque_pixels > 400, "水碗像素过少: {phase:?}");
            assert!(!diag.is_clipped, "水碗边缘被裁切: {phase:?}");
            // 四个画布角像素保持完全透明（无背景污染）
            for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
                let idx = (y * 192 + x) * 4;
                assert_eq!(frame.rgba[idx + 3], 0);
            }
        }
    }

    #[test]
    fn ripple_phase_changes_lapping_pixels_visibly() {
        let render_at = |phase: f32| {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            draw_water_bowl(
                &mut cv,
                WaterBowlOverlay::new(WaterBowlVisualPhase::Lapping, (-38.0, 0.0), phase),
                (0.0, 0.0),
            );
            cv.into_frame().rgba
        };
        let a = render_at(0.15);
        let b = render_at(0.65);
        assert_ne!(a, b, "不同涟漪相位应产生可见画面变化");
    }
}
