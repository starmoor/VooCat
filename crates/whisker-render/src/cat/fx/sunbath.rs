//! 午后晒太阳暖光斑与猫抓板木屑微特效原语（ID-54）：地面/窗台椭圆暖金光斑、斜向微光尘与抓挠飞屑动线。

use std::f32::consts::TAU;

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 午后晒太阳地面/窗台暖金光斑绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunbathGlowStyle {
    /// 归一化周期相位（任意有限值，内部自动循环）。
    pub phase: f32,
    /// 整体可见度倍率（`0.0..=1.0`，`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 椭圆光斑中心（192×192 猫画布坐标，默认贴近猫身脚下 `(96.0, 146.0)`）。
    pub center: (f32, f32),
    /// 椭圆光斑水平半轴（逻辑像素）。
    pub radius_x: f32,
    /// 椭圆光斑垂直半轴（逻辑像素）。
    pub radius_y: f32,
}

impl SunbathGlowStyle {
    /// 构造默认午后暖金光斑样式。
    pub const fn new(phase: f32) -> Self {
        Self {
            phase,
            intensity: 0.90,
            center: (96.0, 146.0),
            radius_x: 58.0,
            radius_y: 18.0,
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 抓挠猫抓板时飞出的暖棕小木屑与轻动线参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScratchSparksStyle {
    /// 归一化爆发相位（`0.0..=1.0`，控制木屑向外轻抛与淡出）。
    pub phase: f32,
    /// 整体可见度倍率（`0.0..=1.0`，`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 抓挠接触点坐标（192×192 猫画布坐标，默认对齐猫抓板中段 `(142.0, 110.0)`）。
    pub origin_pt: (f32, f32),
}

impl ScratchSparksStyle {
    /// 构造默认抓挠木屑微特效样式。
    pub const fn new(phase: f32) -> Self {
        Self {
            phase,
            intensity: 0.90,
            origin_pt: (142.0, 110.0),
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 绘制地面/窗台椭圆形暖金光斑与柔和斜向微光尘。
///
/// 任何关键浮点参数非有限或强度过低时安全返回 `false` 且不绘制。
pub fn draw_sunbath_glow(cv: &mut Canvas, style: SunbathGlowStyle, origin: (f32, f32)) -> bool {
    if !is_finite_pair(origin)
        || !is_finite_pair(style.center)
        || !style.phase.is_finite()
        || !style.intensity.is_finite()
        || !style.radius_x.is_finite()
        || !style.radius_y.is_finite()
        || style.intensity <= 0.005
        || style.radius_x <= 2.0
        || style.radius_y <= 1.0
    {
        return false;
    }

    let phase = style.phase.rem_euclid(1.0);
    let alpha = style.intensity.clamp(0.0, 1.0);
    let breath = 0.86 + 0.14 * (phase * TAU).sin();
    let cx = style.center.0.clamp(36.0, 156.0);
    let cy = style.center.1.clamp(56.0, 162.0);
    let rx = style.radius_x.clamp(16.0, 72.0);
    let ry = style.radius_y.clamp(6.0, 26.0);
    let t = Transform::from_translate(origin.0, origin.1);

    // 1. 柔和斜向暖金光带（从左上窗棂斜落到地面光斑）
    let mut shaft = PathBuilder::new();
    shaft.move_to((cx - rx * 1.15).max(16.0), 18.0);
    shaft.line_to((cx - rx * 0.35).max(26.0), 18.0);
    shaft.line_to((cx + rx * 0.92).min(176.0), cy);
    shaft.line_to((cx - rx * 0.85).max(16.0), cy);
    shaft.close();
    if let Some(sp) = shaft.finish() {
        cv.fill(&sp, rgba(0xFF_DF_86, (34.0 * breath * alpha) as u8), t);
    }

    // 2. 三层同心椭圆暖金光斑（外晕 + 主光斑 + 奶油金高光核）
    for (scale, hex, base_a) in [
        (1.16f32, 0xFF_C8_5E_u32, 48.0f32),
        (0.94, 0xFF_DF_88, 92.0),
        (0.62, 0xFF_F4_C2, 118.0),
    ] {
        let w = rx * scale;
        let h = ry * scale;
        if let Some(oval) = canvas::oval(cx - w, cy - h, cx + w, cy + h) {
            cv.fill(&oval, rgba(hex, (base_a * breath * alpha) as u8), t);
        }
    }

    // 3. 4 颗轻浮斜向微光尘（在光斑上方缓缓呼吸漂浮）
    let motes = [
        (-26.0f32, -34.0f32, 2.8f32, 0.00f32),
        (-6.0, -52.0, 2.3, 0.28),
        (18.0, -28.0, 2.6, 0.56),
        (32.0, -44.0, 2.1, 0.81),
    ];
    for (ox, oy, r, shift) in motes {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let mx = (cx + ox + u * 8.0 + (u * TAU).sin() * 2.5).clamp(18.0, 174.0);
        let my = (cy + oy - u * 16.0).clamp(16.0, 166.0);
        if let Some(halo) = PathBuilder::from_circle(mx, my, r * 2.0) {
            cv.fill(&halo, rgba(0xFF_D4_6E, (55.0 * fade) as u8), t);
        }
        if let Some(core) = PathBuilder::from_circle(mx, my, r * 0.72) {
            cv.fill(&core, rgba(0xFF_FA_DE, (220.0 * fade) as u8), t);
        }
    }

    true
}

/// 绘制抓挠猫抓板时飞出的暖棕小木屑与两道克制轻动线。
///
/// 任何关键浮点参数非有限或强度过低时安全返回 `false` 且不绘制。
pub fn draw_scratch_sparks(cv: &mut Canvas, style: ScratchSparksStyle, origin: (f32, f32)) -> bool {
    if !is_finite_pair(origin)
        || !is_finite_pair(style.origin_pt)
        || !style.phase.is_finite()
        || !style.intensity.is_finite()
        || style.intensity <= 0.005
    {
        return false;
    }

    let u = style.phase.rem_euclid(1.0);
    let fade = envelope(u) * style.intensity.clamp(0.0, 1.0);
    if fade <= 0.02 {
        return false;
    }

    let ox = style.origin_pt.0.clamp(32.0, 164.0);
    let oy = style.origin_pt.1.clamp(32.0, 160.0);
    let t = Transform::from_translate(origin.0, origin.1);

    // 1. 两道轻快挠抓动线（紧贴接触点短促划出）
    let mut lines = PathBuilder::new();
    let dy = u * 7.5;
    lines.move_to(ox - 6.0, oy - 8.0 + dy);
    lines.quad_to(ox - 11.0, oy - 2.0 + dy, ox - 8.0, oy + 4.0 + dy);
    lines.move_to(ox + 1.0, oy - 5.0 + dy * 0.8);
    lines.quad_to(ox - 3.0, oy + 1.0 + dy * 0.8, ox - 1.0, oy + 6.5 + dy * 0.8);
    if let Some(lp) = lines.finish() {
        cv.stroke(&lp, rgba(0x8C_5E_34, (165.0 * fade) as u8), 2.4, t);
        cv.stroke(&lp, rgba(0xFF_F3_DE, (220.0 * fade) as u8), 1.25, t);
    }

    // 2. 三粒轻抛飞出的暖棕剑麻/木屑（抛物线微落并轻旋）
    let chips = [
        (-16.0f32, -10.0f32, 3.2f32, 0xC9_92_55_u32, 22.0f32),
        (-22.0, 2.0, 2.7, 0xA8_72_3A, -35.0),
        (-10.0, 11.0, 2.4, 0xDF_B4_7A, 48.0),
    ];
    for (vx, vy, size, hex, spin) in chips {
        let px = (ox + vx * (0.35 + 0.85 * u)).clamp(14.0, 178.0);
        let py = (oy + vy * (0.35 + 0.75 * u) + 12.0 * u * u).clamp(14.0, 174.0);
        let ct = Transform::from_rotate(spin * u)
            .post_translate(px, py)
            .post_concat(t);
        let mut chip = PathBuilder::new();
        chip.move_to(-size, -size * 0.45);
        chip.line_to(size, -size * 0.20);
        chip.line_to(size * 0.65, size * 0.55);
        chip.line_to(-size * 0.85, size * 0.35);
        chip.close();
        if let Some(cp) = chip.finish() {
            cv.fill(&cp, rgba(hex, (230.0 * fade) as u8), ct);
            cv.stroke(&cp, rgba(0x5E_3B_1C, (175.0 * fade) as u8), 1.0, ct);
        }
    }

    true
}

fn envelope(u: f32) -> f32 {
    if u < 0.16 {
        u / 0.16
    } else if u > 0.76 {
        ((1.0 - u) / 0.24).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn is_finite_pair((x, y): (f32, f32)) -> bool {
    x.is_finite() && y.is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_opaque(cv: Canvas) -> usize {
        cv.into_frame()
            .rgba
            .chunks_exact(4)
            .filter(|px| px[3] > 0)
            .count()
    }

    #[test]
    fn sunbath_and_scratch_sparks_guard_invalid_inputs() {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        assert!(!draw_sunbath_glow(
            &mut cv,
            SunbathGlowStyle::new(f32::NAN),
            (0.0, 0.0),
        ));
        assert!(!draw_sunbath_glow(
            &mut cv,
            SunbathGlowStyle::new(0.4).with_intensity(0.0),
            (0.0, 0.0),
        ));
        assert!(!draw_scratch_sparks(
            &mut cv,
            ScratchSparksStyle::new(f32::INFINITY),
            (0.0, 0.0),
        ));
        assert!(!draw_scratch_sparks(
            &mut cv,
            ScratchSparksStyle::new(0.4).with_intensity(0.0),
            (0.0, 0.0),
        ));
        assert_eq!(count_opaque(cv), 0);
    }

    #[test]
    fn sunbath_and_scratch_sparks_render_unclipped_and_animate() {
        let mut s_a = Canvas::new(192, 192, 1.0).unwrap();
        let mut s_b = Canvas::new(192, 192, 1.0).unwrap();
        assert!(draw_sunbath_glow(
            &mut s_a,
            SunbathGlowStyle::new(0.18),
            (0.0, 0.0)
        ));
        assert!(draw_sunbath_glow(
            &mut s_b,
            SunbathGlowStyle::new(0.62),
            (0.0, 0.0)
        ));
        let fa = s_a.into_frame();
        let fb = s_b.into_frame();
        assert!(!fa.diagnostics().empty && !fa.diagnostics().is_clipped);
        assert_ne!(fa.rgba, fb.rgba);

        let mut k_a = Canvas::new(192, 192, 1.0).unwrap();
        let mut k_b = Canvas::new(192, 192, 1.0).unwrap();
        assert!(draw_scratch_sparks(
            &mut k_a,
            ScratchSparksStyle::new(0.22),
            (0.0, 0.0)
        ));
        assert!(draw_scratch_sparks(
            &mut k_b,
            ScratchSparksStyle::new(0.58),
            (0.0, 0.0)
        ));
        let ka = k_a.into_frame();
        let kb = k_b.into_frame();
        assert!(!ka.diagnostics().empty && !ka.diagnostics().is_clipped);
        assert_ne!(ka.rgba, kb.rgba);
    }
}
