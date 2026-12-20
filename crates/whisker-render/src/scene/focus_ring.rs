//! 番茄钟极简进度光环角标原语（ID-80）：低干扰安全角落细圆环底轨、圆头进度弧与极简中心微点。

use std::f32::consts::{FRAC_PI_2, TAU};

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::Canvas;

/// `192×192` 猫画布内低干扰左上安全角标中心坐标（避开猫耳、猫身与顶部气泡区）。
const RING_CENTER: (f32, f32) = (34.0, 42.0);
/// 进度圆环逻辑半径（12–16px 轻量角标区间）。
const RING_RADIUS: f32 = 12.6;
/// 进度弧线宽（圆头平滑描边）。
const RING_STROKE: f32 = 2.6;

/// 番茄钟极简进度角标的视觉模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusRingMode {
    /// 专注模式：低饱和暖琥珀色进度弧。
    Focus,
    /// 休息模式：低饱和柔嫩绿色进度弧。
    Break,
}

/// 整窗场景内叠加的番茄钟极简进度光环参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusRingOverlay {
    /// 当前处于专注或休息阶段。
    pub mode: FocusRingMode,
    /// 当前阶段已完成进度 `0.0..=1.0`。
    pub progress: f32,
}

impl FocusRingOverlay {
    /// 构造指定模式与进度的番茄钟进度角标参数。
    pub const fn new(mode: FocusRingMode, progress: f32) -> Self {
        Self { mode, progress }
    }
}

/// 在 `cv` 上按 `origin`（通常为 `(0.0, CAT_TOP)`）绘制极简番茄钟进度光环角标。
/// 参数包含非有限值时跳过绘制并返回 `false`。
pub fn draw_focus_ring(cv: &mut Canvas, overlay: FocusRingOverlay, origin: (f32, f32)) -> bool {
    if !overlay.progress.is_finite() || !origin.0.is_finite() || !origin.1.is_finite() {
        return false;
    }
    let p = overlay.progress.clamp(0.0, 1.0);
    let t = Transform::from_translate(origin.0, origin.1);
    let (cx, cy) = RING_CENTER;

    let (track_hex, arc_hex, glow_hex, dot_hex) = match overlay.mode {
        FocusRingMode::Focus => (0xDC_C7_AC, 0xD9_92_45, 0xF4_C9_8E, 0xD2_89_3B),
        FocusRingMode::Break => (0xB7_D4_BF, 0x6A_B6_82, 0xB2_E4_C0, 0x5E_A9_76),
    };

    // 柔和半透明底托，兼顾浅色与深色桌面壁纸可读性且不抢戏
    if let Some(bg) = PathBuilder::from_circle(cx, cy, RING_RADIUS + 3.4) {
        cv.fill(&bg, rgba(0xFA_F6_EF, 0.62), t);
        cv.stroke(&bg, rgba(0x9E_95_89, 0.24), 0.85, t);
    }

    // 细圆环底轨
    if let Some(track) = PathBuilder::from_circle(cx, cy, RING_RADIUS) {
        cv.stroke(&track, rgba(track_hex, 0.44), RING_STROKE, t);
    }

    // 圆头顺时针进度弧（从 12 点钟方向起画）
    if p > 0.004
        && let Some(arc) = build_arc_path(cx, cy, RING_RADIUS, -FRAC_PI_2, p * TAU)
    {
        cv.stroke(&arc, rgba(glow_hex, 0.30), RING_STROKE + 1.8, t);
        cv.stroke(&arc, rgba(arc_hex, 0.92), RING_STROKE, t);
    }

    // 极简中心微点（配合柔和微光点睛，不放文字以保持 1x 清晰度）
    if let Some(halo) = PathBuilder::from_circle(cx, cy, 4.4) {
        cv.fill(&halo, rgba(glow_hex, 0.26), t);
    }
    if let Some(core) = PathBuilder::from_circle(cx, cy, 2.5) {
        cv.fill(&core, rgba(dot_hex, 0.84), t);
    }
    if let Some(spec) = PathBuilder::from_circle(cx - 0.7, cy - 0.7, 0.85) {
        cv.fill(&spec, rgba(0xFF_FF_FF, 0.72), t);
    }
    true
}

fn build_arc_path(
    cx: f32,
    cy: f32,
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
) -> Option<tiny_skia::Path> {
    let sweep = sweep_rad.clamp(0.0, TAU);
    if sweep <= 1e-4 {
        return None;
    }
    let steps = ((sweep / TAU) * 56.0).ceil().clamp(6.0, 56.0) as usize;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let a = start_rad + sweep * (i as f32 / steps as f32);
        let x = cx + radius * a.cos();
        let y = cy + radius * a.sin();
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.finish()
}

fn rgba(hex: u32, alpha: f32) -> Color {
    let r = ((hex >> 16) & 0xFF) as u8;
    let g = ((hex >> 8) & 0xFF) as u8;
    let b = (hex & 0xFF) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(r, g, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_non_finite_inputs_with_zero_pixels() {
        for bad in [
            FocusRingOverlay::new(FocusRingMode::Focus, f32::NAN),
            FocusRingOverlay::new(FocusRingMode::Break, f32::INFINITY),
            FocusRingOverlay::new(FocusRingMode::Focus, f32::NEG_INFINITY),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_focus_ring(&mut cv, bad, (0.0, 0.0)));
            let frame = cv.into_frame();
            assert!(frame.rgba.chunks_exact(4).all(|px| px[3] == 0));
        }
    }

    #[test]
    fn renders_focus_and_break_modes_unclipped_with_clean_corners() {
        let render = |mode: FocusRingMode, p: f32| {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(draw_focus_ring(
                &mut cv,
                FocusRingOverlay::new(mode, p),
                (0.0, 0.0)
            ));
            cv.into_frame()
        };
        let focus_mid = render(FocusRingMode::Focus, 0.68);
        let break_mid = render(FocusRingMode::Break, 0.68);
        let focus_zero = render(FocusRingMode::Focus, 0.0);

        for f in [&focus_mid, &break_mid, &focus_zero] {
            let diag = f.diagnostics();
            assert!(diag.opaque_pixels > 200);
            assert!(!diag.is_clipped);
            for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
                let idx = (y * 192 + x) * 4;
                assert_eq!(f.rgba[idx + 3], 0);
            }
        }
        assert_ne!(focus_mid.rgba, break_mid.rgba, "专注与休息配色应区分");
        assert_ne!(focus_mid.rgba, focus_zero.rgba, "进度弧应随进度变化");
    }
}
