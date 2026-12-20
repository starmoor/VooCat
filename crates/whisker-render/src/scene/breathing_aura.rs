//! 专注呼吸引导柔和光环原语（ID-76）：低饱和薄荷青/柔天蓝同心光晕与吸停呼停四阶段缓动。

use std::f32::consts::{PI, TAU};

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::{self, Canvas};

/// `192×192` 猫画布内呼吸光环的默认中心点（贴合坐姿/趴姿猫躯干中心背后）。
const AURA_CENTER: (f32, f32) = (108.0, 106.0);

/// 专注呼吸引导的四阶段节奏（4-4-4-4 或 4-7-8 均映射至此四态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreathingAuraPhase {
    /// 吸气：光环柔和舒展、微光渐亮。
    Inhale,
    /// 屏息（满吸）：光环轻驻于舒展态并伴随极轻脉冲。
    HoldIn,
    /// 呼气：光环缓慢内收、明度柔降。
    Exhale,
    /// 呼后停顿：低饱和静谧余韵，等待下一轮吸气。
    HoldOut,
}

/// 整窗场景内叠加的呼吸引导柔和光环参数（绘于猫身之后，不遮挡猫体与气泡）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreathingAuraOverlay {
    /// 当前呼吸节奏阶段。
    pub phase: BreathingAuraPhase,
    /// 当前阶段归一化进度 `0.0..=1.0`。
    pub progress: f32,
}

impl BreathingAuraOverlay {
    /// 构造指定呼吸阶段与进度的光环参数。
    pub const fn new(phase: BreathingAuraPhase, progress: f32) -> Self {
        Self { phase, progress }
    }
}

/// 在 `cv` 上按 `origin`（通常为 `(0.0, CAT_TOP)`）绘制柔和同心呼吸光环。
/// 参数包含非有限值时跳过绘制并返回 `false`。
pub fn draw_breathing_aura(
    cv: &mut Canvas,
    overlay: BreathingAuraOverlay,
    origin: (f32, f32),
) -> bool {
    if !overlay.progress.is_finite() || !origin.0.is_finite() || !origin.1.is_finite() {
        return false;
    }
    let p = overlay.progress.clamp(0.0, 1.0);
    let (expand, glow) = phase_envelope(overlay.phase, p);
    let t = Transform::from_translate(origin.0, origin.1);
    let (cx, cy) = AURA_CENTER;

    // 4 层低饱和同心柔晕（薄荷青 -> 柔天蓝 -> 雾白青），最大半径 <= 76px，确保不触边裁切
    let outer_r = 46.0 + 30.0 * expand;
    let mid_r = 35.0 + 24.0 * expand;
    let inner_r = 25.0 + 18.0 * expand;
    let core_r = 16.0 + 11.0 * expand;

    fill_circle(cv, cx, cy, outer_r, rgba(0x96_D8_E6, 0.08 * glow), t);
    fill_circle(cv, cx, cy, mid_r, rgba(0x88_D8_CC, 0.12 * glow), t);
    fill_circle(cv, cx, cy, inner_r, rgba(0xB8_EC_E4, 0.16 * glow), t);
    fill_circle(cv, cx, cy, core_r, rgba(0xE2_F8_F5, 0.15 * glow), t);

    // 2 道细柔同心呼吸环线，清晰传达吸气舒展与呼气收拢的节奏感
    if let Some(ring_outer) = ellipse(cx, cy, outer_r * 0.94, outer_r * 0.90) {
        cv.stroke(&ring_outer, rgba(0x86_CE_DE, 0.30 * glow), 1.35, t);
    }
    if let Some(ring_inner) = ellipse(cx, cy, mid_r * 0.96, mid_r * 0.92) {
        cv.stroke(&ring_inner, rgba(0xC4_F2_EC, 0.38 * glow), 1.05, t);
    }

    // 4 颗克制微光浮尘，随呼吸半径轻轻起伏，增加呼吸层次感而不抢猫主体视线
    let mote_orbit = mid_r * 0.92 + 5.0 * expand;
    for i in 0..4 {
        let angle = (i as f32) * (TAU / 4.0) + 0.55 + 0.12 * expand;
        let mx = cx + mote_orbit * angle.cos();
        let my = cy + mote_orbit * 0.90 * angle.sin();
        let r = 1.6 + 0.9 * expand;
        fill_circle(cv, mx, my, r * 1.9, rgba(0xA6_E6_DF, 0.18 * glow), t);
        fill_circle(cv, mx, my, r, rgba(0xE8_FA_F8, 0.58 * glow), t);
    }
    true
}

fn phase_envelope(phase: BreathingAuraPhase, p: f32) -> (f32, f32) {
    let ease = 0.5 - 0.5 * (p * PI).cos();
    match phase {
        BreathingAuraPhase::Inhale => (0.18 + 0.82 * ease, 0.56 + 0.44 * ease),
        BreathingAuraPhase::HoldIn => {
            let pulse = 0.5 + 0.5 * (p * TAU).sin();
            (0.97 + 0.03 * pulse, 0.92 + 0.08 * pulse)
        }
        BreathingAuraPhase::Exhale => (1.0 - 0.82 * ease, 1.0 - 0.46 * ease),
        BreathingAuraPhase::HoldOut => {
            let calm = 0.5 + 0.5 * (p * PI).sin();
            (0.18, 0.40 + 0.08 * calm)
        }
    }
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

fn fill_circle(cv: &mut Canvas, cx: f32, cy: f32, r: f32, color: Color, t: Transform) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        cv.fill(&path, color, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_non_finite_inputs_with_zero_pixels() {
        for bad in [
            BreathingAuraOverlay::new(BreathingAuraPhase::Inhale, f32::NAN),
            BreathingAuraOverlay::new(BreathingAuraPhase::Exhale, f32::INFINITY),
            BreathingAuraOverlay::new(BreathingAuraPhase::HoldIn, f32::NEG_INFINITY),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_breathing_aura(&mut cv, bad, (0.0, 0.0)));
            let frame = cv.into_frame();
            assert!(frame.rgba.chunks_exact(4).all(|px| px[3] == 0));
        }
    }

    #[test]
    fn renders_all_four_phases_unclipped_with_clean_corners() {
        for phase in [
            BreathingAuraPhase::Inhale,
            BreathingAuraPhase::HoldIn,
            BreathingAuraPhase::Exhale,
            BreathingAuraPhase::HoldOut,
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(draw_breathing_aura(
                &mut cv,
                BreathingAuraOverlay::new(phase, 0.65),
                (0.0, 0.0)
            ));
            let frame = cv.into_frame();
            let diag = frame.diagnostics();
            assert!(diag.opaque_pixels > 500, "呼吸光环有效像素过少: {phase:?}");
            assert!(!diag.is_clipped, "呼吸光环边缘被裁切: {phase:?}");
            for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
                let idx = (y * 192 + x) * 4;
                assert_eq!(frame.rgba[idx + 3], 0);
            }
        }
    }

    #[test]
    fn inhale_progress_expands_halo_visibly() {
        let render = |p: f32| {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            draw_breathing_aura(
                &mut cv,
                BreathingAuraOverlay::new(BreathingAuraPhase::Inhale, p),
                (0.0, 0.0),
            );
            cv.into_frame()
        };
        let early = render(0.1);
        let late = render(0.9);
        assert_ne!(early.rgba, late.rgba);
        assert!(late.diagnostics().opaque_pixels > early.diagnostics().opaque_pixels);
    }
}
