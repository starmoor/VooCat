//! 照顾仪式感与馋嘴特效渲染原语（ID-88）：预乘 Alpha 安全、高 DPI 矢量绘制抖水甩毛水珠、擦身柔云与馋嘴微星三款轻盈微特效。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 照顾仪式感与馋嘴特效种类（对齐内核 `RitualCueKind`，零文字、无数值焦虑）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RitualFxKind {
    /// 抖水甩毛水珠：以猫身为中心向外飞溅的晶莹小水珠弧线与微高光。
    BathShake,
    /// 擦身柔云：围绕猫背轻柔擦拭的半透明暖白软毛巾小云团与轻柔闪光。
    TowelRub,
    /// 馋嘴微星：在嘴角/上方安全区轻跳的小星星与渴望小泡泡。
    CravingPeek,
}

/// 照顾仪式感特效绘制规格（锚点为 `192×192` 猫逻辑画布坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RitualFxSpec {
    pub kind: RitualFxKind,
    /// 归一化动画相位（任意有限值，内部取 `rem_euclid(1.0)` 或钳位至 `0.0..=1.0`）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 基准锚点 X（`192×192` 猫画布坐标）。
    pub anchor_x: f32,
    /// 基准锚点 Y（`192×192` 猫画布坐标）。
    pub anchor_y: f32,
}

impl RitualFxSpec {
    /// 按种类与相位构造默认安全区锚点规格。
    pub const fn new(kind: RitualFxKind, phase: f32) -> Self {
        let (anchor_x, anchor_y) = match kind {
            RitualFxKind::BathShake => (96.0, 96.0),
            RitualFxKind::TowelRub => (96.0, 88.0),
            RitualFxKind::CravingPeek => (142.0, 72.0),
        };
        Self {
            kind,
            phase,
            intensity: 1.0,
            anchor_x,
            anchor_y,
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    /// 自定义基准锚点。
    pub const fn with_anchor(mut self, anchor_x: f32, anchor_y: f32) -> Self {
        self.anchor_x = anchor_x;
        self.anchor_y = anchor_y;
        self
    }
}

/// 在画布 `origin` 偏移处绘制照顾仪式感微特效；任何关键浮点非有限或强度过低时安全返回 `false`。
pub fn draw_ritual_fx(cv: &mut Canvas, spec: RitualFxSpec, origin: (f32, f32)) -> bool {
    if !spec.phase.is_finite()
        || !spec.intensity.is_finite()
        || !spec.anchor_x.is_finite()
        || !spec.anchor_y.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
        || spec.intensity <= 0.005
    {
        return false;
    }

    let phase = spec.phase.clamp(0.0, 1.0);
    let alpha = spec.intensity.clamp(0.0, 1.0);
    let ax = spec.anchor_x.clamp(28.0, 164.0);
    let ay = spec.anchor_y.clamp(28.0, 162.0);
    let t = Transform::from_translate(origin.0, origin.1);

    match spec.kind {
        RitualFxKind::BathShake => draw_bath_shake(cv, (ax, ay), phase, alpha, t),
        RitualFxKind::TowelRub => draw_towel_rub(cv, (ax, ay), phase, alpha, t),
        RitualFxKind::CravingPeek => draw_craving_peek(cv, (ax, ay), phase, alpha, t),
    }
    true
}

/// 抖水甩毛水珠：围绕猫身呈左右对称飞溅的 8 颗晶莹水珠与短促甩动弧线。
fn draw_bath_shake(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    // 首尾轻柔包络保证相位 0.0 / 1.0 过渡自然，但在 0.0 仍保有少量可见水花起手
    let fade = (0.38 + 0.62 * (phase * PI).sin()) * alpha;

    // 两侧轻盈抖动水弧
    for side in [-1.0f32, 1.0] {
        let mut arc = PathBuilder::new();
        let spread = 24.0 + 18.0 * phase;
        arc.move_to(ax + side * (spread - 6.0), ay - 14.0 - 6.0 * phase);
        arc.quad_to(
            ax + side * (spread + 10.0),
            ay - 2.0,
            ax + side * (spread - 3.0),
            ay + 12.0 + 4.0 * phase,
        );
        if let Some(p) = arc.finish() {
            cv.stroke(&p, rgba(0xB8_E6_FF, (145.0 * fade) as u8), 1.6, t);
        }
    }

    // 8 颗晶莹飞溅水珠（带白高光点）
    for i in 0..8 {
        let ang = (i as f32 / 8.0) * TAU + phase * 0.45;
        let reach = 26.0 + 22.0 * phase + (i % 2) as f32 * 5.0;
        let px = (ax + ang.cos() * reach).clamp(12.0, 180.0);
        let py = (ay + ang.sin() * reach * 0.72 - 6.0 * phase).clamp(12.0, 180.0);
        let r = (2.2 + (i % 3) as f32 * 0.55) * (1.0 - 0.25 * phase);
        if let Some(drop) = PathBuilder::from_circle(px, py, r) {
            cv.fill(&drop, rgba(0xD8_F0_FF, (215.0 * fade) as u8), t);
            cv.stroke(&drop, rgba(0x5B_84_A6, (150.0 * fade) as u8), 0.9, t);
        }
        if let Some(spec) =
            PathBuilder::from_circle(px - r * 0.3, py - r * 0.3, (r * 0.35).max(0.6))
        {
            cv.fill(&spec, rgba(0xFF_FF_FF, (230.0 * fade) as u8), t);
        }
    }
}

/// 擦身柔云：围绕猫背轻柔来回擦拭的暖白毛巾云团与 2 枚温润闪光。
fn draw_towel_rub(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    let sway_x = (phase * TAU).sin() * 14.0;
    let sway_y = (phase * TAU * 2.0).cos() * 3.5;
    let cx = (ax + sway_x).clamp(32.0, 160.0);
    let cy = (ay - 8.0 + sway_y).clamp(24.0, 152.0);
    let fade = (0.48 + 0.52 * (phase * PI).sin()) * alpha;

    // 柔和暖白小云团（由 3 个圆润云瓣组成）
    let puffs = [
        (-10.0f32, 2.0f32, 8.8f32),
        (0.0, -3.5, 11.2),
        (10.5, 2.0, 8.5),
    ];
    for (ox, oy, r) in puffs {
        if let Some(puff) = PathBuilder::from_circle(cx + ox, cy + oy, r) {
            cv.fill(&puff, rgba(0xFC_F7_EE, (165.0 * fade) as u8), t);
            cv.stroke(&puff, rgba(0xA4_96_84, (105.0 * fade) as u8), 1.0, t);
        }
    }

    // 擦拭后浮现的 2 枚干净微光十字星
    for (ox, oy, r, shift) in [(-18.0f32, -10.0f32, 4.4f32, 0.0f32), (19.0, -8.0, 3.6, 0.5)] {
        let tw = (0.35 + 0.65 * ((phase + shift) * PI).sin().abs()) * alpha;
        let sx = (ax + ox).clamp(14.0, 178.0);
        let sy = (ay + oy - 4.0 * phase).clamp(14.0, 178.0);
        if let Some(star) = sparkle_path(sx, sy, r, r * 0.34) {
            cv.fill(&star, rgba(0xFF_F2_C6, (225.0 * tw) as u8), t);
        }
    }
}

/// 馋嘴微星：嘴角/上方安全区轻跳的渴望小泡泡与 2 颗暖金跳动小星星（无文字）。
fn draw_craving_peek(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    let bounce = (phase * TAU).sin() * 4.0;
    let fade = (0.45 + 0.55 * (phase * PI).sin()) * alpha;

    // 递增的 2 颗小圆渴望泡泡
    for (ox, oy, r) in [(-10.0f32, 12.0f32, 2.8f32), (-3.0, 4.0, 4.2)] {
        let px = (ax + ox).clamp(14.0, 178.0);
        let py = (ay + oy + bounce * 0.5).clamp(14.0, 178.0);
        if let Some(b) = PathBuilder::from_circle(px, py, r) {
            cv.fill(&b, rgba(0xFF_F8_EE, (195.0 * fade) as u8), t);
            cv.stroke(&b, rgba(0x9E_7A_58, (135.0 * fade) as u8), 0.95, t);
        }
    }

    // 主渴望小泡泡（内嵌暖金星星，无文字）
    let bx = (ax + 8.0).clamp(20.0, 172.0);
    let by = (ay - 9.0 + bounce).clamp(20.0, 168.0);
    if let Some(main_b) = PathBuilder::from_circle(bx, by, 10.2) {
        cv.fill(&main_b, rgba(0xFF_F8_EE, (215.0 * fade) as u8), t);
        cv.stroke(&main_b, rgba(0x9E_7A_58, (145.0 * fade) as u8), 1.15, t);
    }
    if let Some(star) = sparkle_path(bx, by, 5.2, 2.0) {
        cv.fill(&star, rgba(0xF5_B9_42, (235.0 * alpha) as u8), t);
    }

    // 泡泡外侧轻跳小微星
    let sx = (bx + 12.0).clamp(14.0, 180.0);
    let sy = (by - 8.0 - bounce * 0.6).clamp(14.0, 180.0);
    if let Some(tw) = sparkle_path(sx, sy, 3.0, 1.1) {
        cv.fill(&tw, rgba(0xFF_D8_6B, (210.0 * alpha) as u8), t);
    }
}

fn sparkle_path(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - outer);
    pb.line_to(cx + inner, cy - inner);
    pb.line_to(cx + outer, cy);
    pb.line_to(cx + inner, cy + inner);
    pb.line_to(cx, cy + outer);
    pb.line_to(cx - inner, cy + inner);
    pb.line_to(cx - outer, cy);
    pb.line_to(cx - inner, cy - inner);
    pb.close();
    pb.finish()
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
    fn ritual_fx_guards_zero_intensity_and_non_finite_inputs() {
        for bad in [
            RitualFxSpec::new(RitualFxKind::BathShake, f32::NAN),
            RitualFxSpec::new(RitualFxKind::TowelRub, 0.4).with_intensity(0.0),
            RitualFxSpec::new(RitualFxKind::CravingPeek, f32::INFINITY),
            RitualFxSpec::new(RitualFxKind::BathShake, 0.3).with_anchor(f32::NEG_INFINITY, 80.0),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_ritual_fx(&mut cv, bad, (0.0, 0.0)));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn all_three_ritual_fx_render_across_phases_premultiplied_and_unclipped() {
        for kind in [
            RitualFxKind::BathShake,
            RitualFxKind::TowelRub,
            RitualFxKind::CravingPeek,
        ] {
            let render = |p: f32| {
                let mut cv = Canvas::new(192, 192, 2.0).unwrap();
                assert!(draw_ritual_fx(
                    &mut cv,
                    RitualFxSpec::new(kind, p),
                    (0.0, 0.0)
                ));
                cv.into_frame()
            };
            let f0 = render(0.0);
            let f_mid = render(0.5);
            let f1 = render(1.0);
            assert_premul_and_unclipped(&f0, "RitualFx phase=0.0");
            assert_premul_and_unclipped(&f_mid, "RitualFx phase=0.5");
            assert_premul_and_unclipped(&f1, "RitualFx phase=1.0");
            assert_ne!(
                f0.rgba, f_mid.rgba,
                "{kind:?} 相位 0.0 与 0.5 应呈现动画差异"
            );
        }
    }
}
