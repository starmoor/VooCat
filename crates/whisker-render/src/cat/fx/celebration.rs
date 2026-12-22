//! 纪念日/里程碑轻庆祝彩屑特效原语（ID-88）：预乘 Alpha 安全、高 DPI 矢量绘制四色小彩屑与四角微星抛物弧线绽放效果。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 四色克制柔和小彩屑配色：暖杏、淡金、鼠尾草绿、浅樱粉。
const CONFETTI_PALETTE: [u32; 4] = [0xF6_B2_7A, 0xF5_D4_70, 0x7A_C2_92, 0xF4_A6_B8];

/// 纪念日/里程碑轻庆祝彩屑绘制参数（锚点为 `192×192` 猫逻辑画布坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CelebrationFxSpec {
    /// 归一化播放相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 绽放基准锚点 X（`192×192` 猫画布坐标）。
    pub anchor_x: f32,
    /// 绽放基准锚点 Y（`192×192` 猫画布坐标）。
    pub anchor_y: f32,
    /// 确定性随机种子（不同种子生成不同角度/色彩/错落节奏）。
    pub seed: u32,
}

impl CelebrationFxSpec {
    /// 构造默认锚点（猫头上方安全区，绝不侵入顶部气泡区）的轻庆祝彩屑规格。
    pub const fn new(phase: f32, seed: u32) -> Self {
        Self {
            phase,
            intensity: 1.0,
            anchor_x: 96.0,
            anchor_y: 52.0,
            seed,
        }
    }

    /// 设置整体可见度倍率。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    /// 自定义绽放基准锚点。
    pub const fn with_anchor(mut self, anchor_x: f32, anchor_y: f32) -> Self {
        self.anchor_x = anchor_x;
        self.anchor_y = anchor_y;
        self
    }
}

/// 在画布 `origin` 偏移处绘制纪念日/里程碑轻庆祝彩屑与微星；非有限参数或零强度时安全返回 `false`。
pub fn draw_celebration_fx(cv: &mut Canvas, spec: CelebrationFxSpec, origin: (f32, f32)) -> bool {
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

    let p = spec.phase.clamp(0.0, 1.0);
    let alpha = spec.intensity.clamp(0.0, 1.0);
    let ax = spec.anchor_x.clamp(38.0, 154.0);
    let ay = spec.anchor_y.clamp(30.0, 118.0);
    let t = Transform::from_translate(origin.0, origin.1);

    // 首尾保留轻盈可见度并柔和淡出，避免突兀跳变
    let fade = if p < 0.12 {
        (0.55 + 0.45 * (p / 0.12)) * alpha
    } else if p > 0.72 {
        (0.18 + 0.82 * ((1.0 - p) / 0.28).clamp(0.0, 1.0)) * alpha
    } else {
        alpha
    };

    let mut rng = spec.seed.wrapping_add(0x9E37_79B9).max(1);
    let mut next_u01 = || -> f32 {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        (rng >> 8) as f32 / ((1u32 << 24) as f32)
    };

    // 1. 12 片沿抛物弧线绽放落下的四色小彩屑
    for i in 0..12 {
        let base_ang = -PI + (i as f32 + 0.5) / 12.0 * PI;
        let jitter_ang = (next_u01() - 0.5) * 0.28;
        let ang = base_ang + jitter_ang;
        let speed = 28.0 + next_u01() * 26.0;
        let gravity = 34.0 + next_u01() * 14.0;
        let spin = (next_u01() * TAU) + p * (2.5 + next_u01() * 2.5) * PI;
        let color_hex = CONFETTI_PALETTE[(i + (spec.seed as usize)) % CONFETTI_PALETTE.len()];

        // 初段向外上方散开，后段受轻微重力轻盈下落
        let flight = 0.14 + 0.86 * p;
        let cx = (ax + ang.cos() * speed * flight).clamp(14.0, 178.0);
        let cy = (ay + ang.sin() * speed * flight * 0.78 + gravity * p * p).clamp(14.0, 178.0);

        let w = 2.6 + (i % 2) as f32 * 0.8;
        let h = 1.45;
        let (cs, sn) = (spin.cos(), spin.sin());
        let corners = [(-w, -h), (w, -h), (w, h), (-w, h)];
        let mut pb = PathBuilder::new();
        for (idx, (lx, ly)) in corners.into_iter().enumerate() {
            let px = (cx + lx * cs - ly * sn).clamp(6.0, 186.0);
            let py = (cy + lx * sn + ly * cs).clamp(6.0, 186.0);
            if idx == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        pb.close();
        if let Some(chip) = pb.finish() {
            cv.fill(&chip, rgba(color_hex, (220.0 * fade) as u8), t);
            cv.stroke(&chip, rgba(0x5A_46_38, (110.0 * fade) as u8), 0.7, t);
        }
    }

    // 2. 4 枚错落闪烁的淡金/暖白四角微星
    for i in 0..4 {
        let ang = -PI * 0.85 + (i as f32 / 3.0) * (PI * 0.70);
        let dist = 20.0 + 24.0 * p + (next_u01() - 0.5) * 8.0;
        let sx = (ax + ang.cos() * dist).clamp(16.0, 176.0);
        let sy = (ay + ang.sin() * dist * 0.72 + 10.0 * p * p).clamp(16.0, 176.0);
        let tw = 0.45 + 0.55 * ((p + i as f32 * 0.25) * TAU).sin().abs();
        let outer = (3.4 + (i % 2) as f32 * 1.1) * (0.75 + 0.25 * tw);
        if let Some(star) = sparkle_path(sx, sy, outer, outer * 0.34) {
            let hex = if i % 2 == 0 { 0xFF_E0_82 } else { 0xFF_F6_D4 };
            cv.fill(&star, rgba(hex, (235.0 * fade * tw) as u8), t);
        }
    }

    true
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
    fn celebration_fx_guards_zero_intensity_and_non_finite_inputs() {
        for bad in [
            CelebrationFxSpec::new(f32::NAN, 1),
            CelebrationFxSpec::new(0.4, 2).with_intensity(0.0),
            CelebrationFxSpec::new(f32::INFINITY, 3),
            CelebrationFxSpec::new(0.3, 4).with_anchor(f32::NEG_INFINITY, 52.0),
        ] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(!draw_celebration_fx(&mut cv, bad, (0.0, 0.0)));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn celebration_fx_renders_across_phases_and_seeds_safely() {
        let render = |p: f32, seed: u32| {
            let mut cv = Canvas::new(192, 192, 2.0).unwrap();
            assert!(draw_celebration_fx(
                &mut cv,
                CelebrationFxSpec::new(p, seed),
                (0.0, 0.0)
            ));
            cv.into_frame()
        };

        let f0 = render(0.0, 42);
        let f35 = render(0.35, 42);
        let f70 = render(0.7, 42);
        let f100 = render(1.0, 42);
        let f_alt = render(0.35, 99);
        let f_repeat = render(0.35, 42);

        assert_premul_and_unclipped(&f0, "CelebrationFx phase=0.0");
        assert_premul_and_unclipped(&f35, "CelebrationFx phase=0.35");
        assert_premul_and_unclipped(&f70, "CelebrationFx phase=0.7");
        assert_premul_and_unclipped(&f100, "CelebrationFx phase=1.0");
        assert_premul_and_unclipped(&f_alt, "CelebrationFx alt seed");

        assert_eq!(f35.rgba, f_repeat.rgba, "同种子同相位必须确定性可复现");
        assert_ne!(f0.rgba, f35.rgba);
        assert_ne!(f35.rgba, f70.rgba);
        assert_ne!(f70.rgba, f100.rgba);
        assert_ne!(f35.rgba, f_alt.rgba, "不同种子应产生不同彩屑布局");
    }
}
