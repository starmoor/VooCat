//! 专注站岗「小盾牌」角标渲染原语（ID-87）：预乘 Alpha 安全、高 DPI 矢量圆角盾牌、呼吸微光与极简对勾微纹。

use std::f32::consts::TAU;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::Canvas;

/// `192×192` 猫画布内默认左下安全角标中心（避开猫脸、脚掌、气泡、左上 `focus_ring` 与右下 `pomodoro_capsule`）。
pub const FOCUS_GUARD_CENTER: (f32, f32) = (28.0, 168.0);
/// 盾牌主体逻辑半宽与半高。
const SHIELD_HALF_W: f32 = 8.4;
const SHIELD_HALF_H: f32 = 9.8;

/// 专注站岗「小盾牌」纯数据规格。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusGuardSpec {
    /// 是否激活显示（`false` 时严格跳过绘制）。
    pub active: bool,
    /// 呼吸微光相位（任意有限值，内部取 `rem_euclid(1.0)`）。
    pub pulse_phase: f32,
    /// 是否使用深色主题配色（`false` 为浅色暖奶白底托）。
    pub dark_mode: bool,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.005` 时不绘制）。
    pub intensity: f32,
}

impl Default for FocusGuardSpec {
    fn default() -> Self {
        Self {
            active: false,
            pulse_phase: 0.0,
            dark_mode: false,
            intensity: 1.0,
        }
    }
}

impl FocusGuardSpec {
    /// 构造默认激活、浅色主题的专注站岗小盾牌规格。
    pub const fn new(pulse_phase: f32) -> Self {
        Self {
            active: true,
            pulse_phase,
            dark_mode: false,
            intensity: 1.0,
        }
    }

    /// 设置深/浅色主题。
    pub const fn with_dark_mode(mut self, dark_mode: bool) -> Self {
        self.dark_mode = dark_mode;
        self
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 在 `cv` 默认左下安全角标位置绘制「小盾牌安静站岗」微状态角标；无效或未激活参数返回 `false`。
pub fn draw_focus_guard(cv: &mut Canvas, spec: FocusGuardSpec, origin: (f32, f32)) -> bool {
    draw_focus_guard_at(cv, spec, FOCUS_GUARD_CENTER, origin)
}

/// 在指定逻辑中心 `center` 绘制「小盾牌安静站岗」角标（供后续 `SceneOverlays` 挂载或独立复用）。
pub fn draw_focus_guard_at(
    cv: &mut Canvas,
    spec: FocusGuardSpec,
    center: (f32, f32),
    origin: (f32, f32),
) -> bool {
    if !spec.active
        || !spec.pulse_phase.is_finite()
        || !spec.intensity.is_finite()
        || !center.0.is_finite()
        || !center.1.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
        || spec.intensity <= 0.005
    {
        return false;
    }

    let alpha = spec.intensity.clamp(0.0, 1.0);
    let phase = spec.pulse_phase.rem_euclid(1.0);
    let breath = 0.5 + 0.5 * (phase * TAU).sin();
    let cx = center.0.clamp(16.0, 176.0);
    let cy = center.1.clamp(16.0, 176.0);
    let t = Transform::from_translate(origin.0, origin.1);

    let (halo_hex, shadow_alpha, bg_hex, bg_alpha, rim_hex, fill_top_hex, border_hex, glyph_hex) =
        if spec.dark_mode {
            (
                0x8E_D1_A3, 0.22, 0x24_22_20, 0.84, 0xE8_DE_D2, 0x5E_A9_76, 0xC8_F0_D3, 0xF7_F2_E9,
            )
        } else {
            (
                0xF4_C9_8E, 0.11, 0xFA_F6_EF, 0.88, 0x9E_95_89, 0x6A_B6_82, 0x4A_7E_5C, 0xFF_FF_FF,
            )
        };

    // 1. 柔和呼吸微光晕（低干扰、克制不抢戏）
    if let Some(halo) = PathBuilder::from_circle(cx, cy, 12.6 + breath * 1.8) {
        cv.fill(&halo, rgba(halo_hex, (0.16 + 0.14 * breath) * alpha), t);
    }

    // 2. 轻柔底托投影与圆角圆形衬底
    if let Some(shadow) = PathBuilder::from_circle(cx, cy + 1.1, 11.4) {
        cv.fill(&shadow, rgba(0x1C_16_10, shadow_alpha * alpha), t);
    }
    if let Some(bg) = PathBuilder::from_circle(cx, cy, 11.0) {
        cv.fill(&bg, rgba(bg_hex, bg_alpha * alpha), t);
        cv.stroke(&bg, rgba(rim_hex, 0.28 * alpha), 0.9, t);
    }

    // 3. 圆润矢量小盾牌主体 + 顶部微高光 + 1px 细腻描边
    if let Some(shield) = shield_path(cx, cy + 0.2, SHIELD_HALF_W * 0.78, SHIELD_HALF_H * 0.76) {
        cv.fill(&shield, rgba(fill_top_hex, 0.94 * alpha), t);
        cv.clipped(&shield, t, |sub| {
            if let Some(sheen) = PathBuilder::from_circle(cx - 1.6, cy - 4.0, 5.2) {
                sub.fill(
                    &sheen,
                    rgba(0xFF_FF_FF, 0.28 * alpha),
                    Transform::identity(),
                );
            }
        });
        cv.stroke(&shield, rgba(border_hex, 0.88 * alpha), 1.0, t);
    }

    // 4. 盾牌内部极简对勾微纹（无文字，1x/2x DPI 均清晰）
    let mut check = PathBuilder::new();
    check.move_to(cx - 2.6, cy + 0.1);
    check.line_to(cx - 0.7, cy + 2.1);
    check.line_to(cx + 2.8, cy - 1.9);
    if let Some(path) = check.finish() {
        cv.stroke(&path, rgba(glyph_hex, 0.95 * alpha), 1.55, t);
    }

    // 5. 右上角呼吸小星芒微点
    let spark_a = (0.35 + 0.55 * breath) * alpha;
    if let Some(dot) = PathBuilder::from_circle(cx + 5.6, cy - 5.4, 1.15 + 0.35 * breath) {
        cv.fill(&dot, rgba(0xFF_F0_B8, spark_a), t);
    }

    true
}

fn shield_path(cx: f32, cy: f32, hw: f32, hh: f32) -> Option<tiny_skia::Path> {
    let top = cy - hh;
    let bot = cy + hh;
    let shoulder_y = cy - hh * 0.62;
    let mid_y = cy + hh * 0.22;
    let mut pb = PathBuilder::new();
    pb.move_to(cx, top);
    pb.quad_to(cx + hw * 0.55, top + 0.2, cx + hw, shoulder_y);
    pb.cubic_to(cx + hw, mid_y, cx + hw * 0.52, bot - hh * 0.26, cx, bot);
    pb.cubic_to(
        cx - hw * 0.52,
        bot - hh * 0.26,
        cx - hw,
        mid_y,
        cx - hw,
        shoulder_y,
    );
    pb.quad_to(cx - hw * 0.55, top + 0.2, cx, top);
    pb.close();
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

    fn assert_premul_and_unclipped(frame: &crate::frame::Frame, label: &str) {
        let diag = frame.diagnostics();
        assert!(!diag.empty, "{label} 应产生可见像素");
        assert!(!diag.is_clipped, "{label} 不得触碰画布边缘裁切");
        for px in frame.rgba.chunks_exact(4) {
            assert!(
                px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                "{label} 存在预乘越界像素：{px:?}"
            );
        }
    }

    #[test]
    fn focus_guard_guards_inactive_zero_intensity_and_non_finite() {
        for bad in [
            FocusGuardSpec::default(),
            FocusGuardSpec::new(0.2).with_intensity(0.0),
            FocusGuardSpec::new(f32::NAN),
            FocusGuardSpec::new(f32::INFINITY),
            FocusGuardSpec::new(0.3).with_intensity(f32::NEG_INFINITY),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_focus_guard(&mut cv, bad, (0.0, 0.0)));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn focus_guard_renders_light_dark_and_breathing_phases_safely() {
        let render = |spec: FocusGuardSpec| {
            let mut cv = Canvas::new(192, 192, 2.0).unwrap();
            assert!(draw_focus_guard(&mut cv, spec, (0.0, 0.0)));
            cv.into_frame()
        };

        let light_lo = render(FocusGuardSpec::new(0.0));
        let light_hi = render(FocusGuardSpec::new(0.25));
        let dark_hi = render(FocusGuardSpec::new(0.25).with_dark_mode(true));

        assert_premul_and_unclipped(&light_lo, "FocusGuard 浅色低相位");
        assert_premul_and_unclipped(&light_hi, "FocusGuard 浅色高相位");
        assert_premul_and_unclipped(&dark_hi, "FocusGuard 深色高相位");

        assert_ne!(light_lo.rgba, light_hi.rgba, "呼吸相位应产生柔和动画差异");
        assert_ne!(light_hi.rgba, dark_hi.rgba, "浅/深双主题配色应区分");
    }
}
