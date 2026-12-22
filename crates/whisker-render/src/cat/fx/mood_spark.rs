//! 四情绪拟猫声谱伴随微光原语（ID-89）：为问候、依恋、轻哼与俏皮四类声谱提供克制、预乘 Alpha 安全的几何微光动画。

use std::f32::consts::{PI, TAU};

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 与 `ID-89` 四类拟猫声谱对应的伴随微光类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoodSparkKind {
    /// 问候颤音：暖金音符弧光。
    Greeting,
    /// 依恋呼噜：柔和桃粉双小爱心脉冲。
    Affection,
    /// 委屈轻哼：淡蓝微垂小水滴与柔光。
    Whimper,
    /// 俏皮咔哒：明黄咔哒双闪烁星。
    Playful,
}

impl MoodSparkKind {
    /// 全部四类微光。
    pub const ALL: [Self; 4] = [
        Self::Greeting,
        Self::Affection,
        Self::Whimper,
        Self::Playful,
    ];
}

/// 拟猫声谱伴随微光绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoodSparkSpec {
    /// 微光类别。
    pub kind: MoodSparkKind,
    /// 归一化动画相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl MoodSparkSpec {
    /// 以默认 `intensity = 1.0` 构造指定类别与相位的微光规格。
    pub const fn new(kind: MoodSparkKind, phase: f32) -> Self {
        Self {
            kind,
            phase,
            intensity: 1.0,
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 在 `anchor` 处绘制四情绪拟猫声谱伴随微光；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_mood_spark(cv: &mut Canvas, spec: MoodSparkSpec, anchor: (f32, f32)) -> bool {
    if !spec.phase.is_finite()
        || !spec.intensity.is_finite()
        || !anchor.0.is_finite()
        || !anchor.1.is_finite()
        || spec.intensity <= 0.0
    {
        return false;
    }

    let p = spec.phase.clamp(0.0, 1.0);
    let a = spec.intensity.clamp(0.0, 1.0);
    let t = Transform::from_translate(anchor.0, anchor.1);

    // 首尾保持柔和可读的包络，确保相位端点仍有轻盈可见像素
    let env = (0.48 + 0.52 * (p * PI).sin()) * a;

    match spec.kind {
        MoodSparkKind::Greeting => draw_greeting_arc(cv, p, env, t),
        MoodSparkKind::Affection => draw_affection_hearts(cv, p, env, t),
        MoodSparkKind::Whimper => draw_whimper_drop(cv, p, env, t),
        MoodSparkKind::Playful => draw_playful_stars(cv, p, env, t),
    }

    true
}

/// 暖金音符弧光：两条向外轻扩的声音弧线 + 轻跃小音符。
fn draw_greeting_arc(cv: &mut Canvas, p: f32, env: f32, t: Transform) {
    let gold = 0xF7_C9_5C;
    let hi = 0xFF_EA_A8;
    let rim = 0x9E_72_24;

    for (idx, base_r) in [7.5f32, 12.2].into_iter().enumerate() {
        let r = base_r + p * (2.6 + idx as f32 * 1.4);
        let alpha = env * if idx == 0 { 0.95 } else { 0.68 };
        let mut pb = PathBuilder::new();
        for step in 0..=10 {
            let ang = -1.05 + (step as f32 / 10.0) * 1.45;
            let (px, py) = (ang.cos() * r - 2.0, ang.sin() * r);
            if step == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(arc) = pb.finish() {
            cv.stroke(&arc, rgba(rim, (125.0 * alpha) as u8), 2.5, t);
            cv.stroke(&arc, rgba(gold, (235.0 * alpha) as u8), 1.4, t);
        }
    }

    // 轻跃暖金小音符
    let nx = -6.0 + p * 3.0;
    let ny = 2.0 - (p * PI).sin() * 4.2;
    if let Some(head) = PathBuilder::from_circle(nx, ny, 2.5) {
        cv.fill(&head, rgba(gold, (240.0 * env) as u8), t);
        cv.stroke(&head, rgba(rim, (165.0 * env) as u8), 0.85, t);
    }
    let mut stem = PathBuilder::new();
    stem.move_to(nx + 2.1, ny);
    stem.line_to(nx + 2.1, ny - 7.8);
    stem.quad_to(nx + 6.4, ny - 6.8, nx + 6.2, ny - 3.6);
    if let Some(path) = stem.finish() {
        cv.stroke(&path, rgba(rim, (150.0 * env) as u8), 2.1, t);
        cv.stroke(&path, rgba(hi, (240.0 * env) as u8), 1.1, t);
    }
}

/// 柔和桃粉双小爱心脉冲：大/小双心交错轻浮并伴随柔和光晕。
fn draw_affection_hearts(cv: &mut Canvas, p: f32, env: f32, t: Transform) {
    let pink = 0xF4_9B_AD;
    let hi = 0xFD_D2_DC;
    let rim = 0x9E5164;

    let pulse_a = 0.86 + 0.18 * (p * TAU).sin();
    let pulse_b = 0.80 + 0.18 * ((p + 0.35) * TAU).sin();

    // 柔光光晕
    if let Some(glow) = PathBuilder::from_circle(-1.0, -p * 2.5, 11.5 * pulse_a) {
        cv.fill(&glow, rgba(hi, (78.0 * env) as u8), t);
    }

    let cx1 = -4.2;
    let cy1 = 2.0 - p * 4.8;
    if let Some(h1) = heart_path(cx1, cy1, 5.2 * pulse_a) {
        cv.fill(&h1, rgba(pink, (238.0 * env) as u8), t);
        cv.stroke(&h1, rgba(rim, (165.0 * env) as u8), 0.9, t);
    }

    let cx2 = 6.2;
    let cy2 = -4.2 - p * 3.6;
    if let Some(h2) = heart_path(cx2, cy2, 3.6 * pulse_b) {
        cv.fill(&h2, rgba(hi, (235.0 * env) as u8), t);
        cv.stroke(&h2, rgba(rim, (145.0 * env) as u8), 0.75, t);
    }
}

/// 淡蓝微垂小水滴与柔光：轻盈垂落感与细小冷白高光。
fn draw_whimper_drop(cv: &mut Canvas, p: f32, env: f32, t: Transform) {
    let blue = 0x8F_BF_EC;
    let hi = 0xDA_EE_FF;
    let rim = 0x46_6D_94;

    let dy = -3.8 + p * 6.8;
    let sway = (p * PI).sin() * 1.4;

    if let Some(glow) = PathBuilder::from_circle(sway, dy + 1.0, 9.6) {
        cv.fill(&glow, rgba(hi, (82.0 * env) as u8), t);
    }

    if let Some(drop) = teardrop_path(sway, dy, 6.2) {
        cv.fill(&drop, rgba(blue, (235.0 * env) as u8), t);
        cv.stroke(&drop, rgba(rim, (175.0 * env) as u8), 1.0, t);
    }
    if let Some(speck) = PathBuilder::from_circle(sway - 1.6, dy + 1.2, 1.35) {
        cv.fill(&speck, rgba(hi, (220.0 * env) as u8), t);
    }

    // 两侧微垂小弧线
    for side in [-1.0f32, 1.0] {
        let mut pb = PathBuilder::new();
        pb.move_to(sway + side * 7.8, dy - 1.8);
        pb.quad_to(sway + side * 9.5, dy + 2.5, sway + side * 7.2, dy + 5.6);
        if let Some(arc) = pb.finish() {
            cv.stroke(&arc, rgba(blue, (165.0 * env) as u8), 1.1, t);
        }
    }
}

/// 明黄咔哒双闪烁星：主/次四角星反向脉冲旋转，呈现轻快咔哒感。
fn draw_playful_stars(cv: &mut Canvas, p: f32, env: f32, t: Transform) {
    let yellow = 0xFF_DC_5A;
    let hi = 0xFF_F7_CC;
    let rim = 0xA8_80_1E;

    let tw1 = 0.72 + 0.34 * ((p * TAU).cos() * 0.5 + 0.5);
    let tw2 = 0.68 + 0.36 * ((p * TAU + PI).cos() * 0.5 + 0.5);
    let rot1 = p * 0.65;
    let rot2 = -p * 0.78;

    let (x1, y1) = (-4.5 + p * 1.4, -2.5 - (p * PI).sin() * 2.2);
    if let Some(s1) = rotated_sparkle_path(x1, y1, 7.2 * tw1, 2.2 * tw1, rot1) {
        cv.fill(&s1, rgba(yellow, (242.0 * env) as u8), t);
        cv.stroke(&s1, rgba(rim, (165.0 * env) as u8), 0.9, t);
    }

    let (x2, y2) = (6.5 - p * 1.0, 3.8 + (p * PI).sin() * 2.0);
    if let Some(s2) = rotated_sparkle_path(x2, y2, 4.9 * tw2, 1.55 * tw2, rot2) {
        cv.fill(&s2, rgba(hi, (240.0 * env) as u8), t);
        cv.stroke(&s2, rgba(rim, (145.0 * env) as u8), 0.75, t);
    }
}

fn heart_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy + r * 0.85);
    pb.cubic_to(
        cx - r * 1.15,
        cy + r * 0.05,
        cx - r * 1.0,
        cy - r * 0.95,
        cx,
        cy - r * 0.35,
    );
    pb.cubic_to(
        cx + r * 1.0,
        cy - r * 0.95,
        cx + r * 1.15,
        cy + r * 0.05,
        cx,
        cy + r * 0.85,
    );
    pb.close();
    pb.finish()
}

fn teardrop_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - r * 1.15);
    pb.cubic_to(
        cx + r * 0.95,
        cy - r * 0.15,
        cx + r * 0.88,
        cy + r * 0.92,
        cx,
        cy + r * 0.92,
    );
    pb.cubic_to(
        cx - r * 0.88,
        cy + r * 0.92,
        cx - r * 0.95,
        cy - r * 0.15,
        cx,
        cy - r * 1.15,
    );
    pb.close();
    pb.finish()
}

fn rotated_sparkle_path(cx: f32, cy: f32, outer: f32, inner: f32, angle: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for i in 0..8 {
        let ang = angle + (i as f32 / 8.0) * TAU - PI * 0.5;
        let r = if i % 2 == 0 { outer } else { inner };
        let px = cx + ang.cos() * r;
        let py = cy + ang.sin() * r;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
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
    fn mood_spark_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (
                MoodSparkSpec::new(MoodSparkKind::Greeting, 0.3).with_intensity(0.0),
                (48.0, 48.0),
            ),
            (
                MoodSparkSpec::new(MoodSparkKind::Affection, 0.4).with_intensity(-0.5),
                (48.0, 48.0),
            ),
            (
                MoodSparkSpec::new(MoodSparkKind::Whimper, f32::NAN),
                (48.0, 48.0),
            ),
            (
                MoodSparkSpec::new(MoodSparkKind::Playful, f32::INFINITY),
                (48.0, 48.0),
            ),
            (
                MoodSparkSpec::new(MoodSparkKind::Greeting, 0.5).with_intensity(f32::NEG_INFINITY),
                (48.0, 48.0),
            ),
            (
                MoodSparkSpec::new(MoodSparkKind::Affection, 0.2),
                (f32::NAN, 48.0),
            ),
            (
                MoodSparkSpec::new(MoodSparkKind::Whimper, 0.2),
                (48.0, f32::INFINITY),
            ),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_mood_spark(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn mood_spark_kinds_are_distinct_and_evolve_across_phases() {
        let mut kind_frames = Vec::new();
        for kind in MoodSparkKind::ALL {
            let mut phase_frames = Vec::new();
            for p in [0.0f32, 0.35, 0.7, 1.0] {
                let mut cv = Canvas::new(96, 96, 2.0).unwrap();
                assert!(draw_mood_spark(
                    &mut cv,
                    MoodSparkSpec::new(kind, p),
                    (48.0, 48.0)
                ));
                let frame = cv.into_frame();
                assert_premul_and_unclipped(&frame, &format!("MoodSpark::{kind:?} p={p}"));
                phase_frames.push(frame);
            }
            assert_ne!(phase_frames[0].rgba, phase_frames[1].rgba);
            assert_ne!(phase_frames[1].rgba, phase_frames[2].rgba);
            assert_ne!(phase_frames[2].rgba, phase_frames[3].rgba);
            kind_frames.push((kind, phase_frames));
        }

        // 四类两两像素区分
        for i in 0..kind_frames.len() {
            for j in (i + 1)..kind_frames.len() {
                assert_ne!(
                    kind_frames[i].1[1].rgba, kind_frames[j].1[1].rgba,
                    "{:?} 与 {:?} 像素不应完全相同",
                    kind_frames[i].0, kind_frames[j].0
                );
            }
        }

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_mood_spark(
            &mut cv_low,
            MoodSparkSpec::new(MoodSparkKind::Playful, -0.5),
            (48.0, 48.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, kind_frames[3].1[0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_mood_spark(
            &mut cv_high,
            MoodSparkSpec::new(MoodSparkKind::Playful, 1.8),
            (48.0, 48.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, kind_frames[3].1[3].rgba);
    }
}
