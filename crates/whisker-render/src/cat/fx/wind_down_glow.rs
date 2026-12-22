//! 午间小憩与晚安仪式柔光原语（ID-81）：以预乘 Alpha 安全的几何斜阳柔弧、奶白弯月与轻闪烁微星营造安静的歇息氛围。

use std::f32::consts::{PI, TAU};

use tiny_skia::{Path, PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 午间小憩与晚安仪式的柔光模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindDownGlowMode {
    /// 午间小憩：暖琥珀午后斜阳柔弧。
    Nap,
    /// 晚安仪式：静谧奶白弯月与三颗轻闪烁微星。
    Goodnight,
}

impl WindDownGlowMode {
    /// 全部两种模式。
    pub const ALL: [Self; 2] = [Self::Nap, Self::Goodnight];
}

/// 午间小憩与晚安仪式柔光绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindDownGlowSpec {
    /// 柔光模式。
    pub mode: WindDownGlowMode,
    /// 归一化动画相位（`0.0..=1.0`，超出自动钳位）。
    pub phase: f32,
    /// 整体可见度倍率 `0.0..=1.0`（`<= 0.0` 或非有限值时安全 no-op）。
    pub intensity: f32,
}

impl WindDownGlowSpec {
    /// 以默认 `intensity = 1.0` 构造指定模式与相位的柔光规格。
    pub const fn new(mode: WindDownGlowMode, phase: f32) -> Self {
        Self {
            mode,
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

/// 在 `anchor` 处绘制午间小憩或晚安仪式柔光；非有限输入或零/负强度时安全返回 `false`。
pub fn draw_wind_down_glow(cv: &mut Canvas, spec: WindDownGlowSpec, anchor: (f32, f32)) -> bool {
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

    // 柔和呼吸包络，端点仍保留安静可读的微光
    let env = (0.56 + 0.44 * (p * PI).sin()) * a;

    match spec.mode {
        WindDownGlowMode::Nap => draw_nap_sun_arcs(cv, p, env, t),
        WindDownGlowMode::Goodnight => draw_goodnight_moon(cv, p, env, t),
    }

    true
}

/// 暖琥珀午后斜阳柔弧：柔和底晕、三条舒缓斜向光弧与轻浮暖尘。
fn draw_nap_sun_arcs(cv: &mut Canvas, p: f32, env: f32, t: Transform) {
    let amber = 0xF7C670;
    let cream = 0xFFE6AC;
    let warm_rim = 0xC68A3E;

    let drift = (p - 0.5) * 4.5;
    let breath = 0.90 + 0.12 * (p * TAU).sin();

    // 柔和暖光底晕
    if let Some(halo) = PathBuilder::from_circle(drift * 0.4, 0.0, 15.5 * breath) {
        cv.fill(&halo, rgba(cream, (68.0 * env) as u8), t);
    }
    if let Some(core) = PathBuilder::from_circle(drift * 0.4 + 2.0, -3.0, 8.8 * breath) {
        cv.fill(&core, rgba(amber, (92.0 * env) as u8), t);
    }

    // 三条午后斜阳柔弧
    for (idx, (y_off, span, thick)) in [
        (-9.5f32, 16.0f32, 2.8f32),
        (0.0, 18.5, 3.2),
        (9.0, 14.5, 2.4),
    ]
    .into_iter()
    .enumerate()
    {
        let shift = drift + (idx as f32 - 1.0) * 1.1;
        let alpha = env * (0.68 + 0.24 * ((p + idx as f32 * 0.27) * TAU).sin().abs());
        let mut pb = PathBuilder::new();
        pb.move_to(-span * 0.8 + shift, y_off - 4.8);
        pb.quad_to(shift, y_off + 2.2, span * 0.78 + shift, y_off - 1.8);
        if let Some(arc) = pb.finish() {
            cv.stroke(&arc, rgba(warm_rim, (88.0 * alpha) as u8), thick + 1.4, t);
            cv.stroke(&arc, rgba(cream, (215.0 * alpha) as u8), thick, t);
        }
    }

    // 三粒轻浮暖金微尘
    for (i, (bx, by, r)) in [
        (-9.0f32, 6.5f32, 1.5f32),
        (5.5, -9.0, 1.8),
        (11.5, 4.5, 1.3),
    ]
    .into_iter()
    .enumerate()
    {
        let mx = bx + (p * TAU + i as f32 * 1.7).sin() * 2.2;
        let my = by - p * 3.8;
        if let Some(dot) = PathBuilder::from_circle(mx, my, r) {
            cv.fill(&dot, rgba(cream, (205.0 * env) as u8), t);
        }
    }
}

/// 静谧奶白弯月与三颗轻闪烁微星。
fn draw_goodnight_moon(cv: &mut Canvas, p: f32, env: f32, t: Transform) {
    let moon_fill = 0xFAF2DE;
    let moon_rim = 0x7A849C;
    let halo_tint = 0xDCE6FA;
    let star_gold = 0xFFE6A0;
    let star_cool = 0xEEF3FF;

    let bob = -((p * PI).sin()) * 2.6;
    let moon_cx = -3.0;
    let moon_cy = bob;

    // 静谧浅雾蓝光晕
    if let Some(halo) = PathBuilder::from_circle(moon_cx + 1.0, moon_cy, 15.0) {
        cv.fill(&halo, rgba(halo_tint, (72.0 * env) as u8), t);
    }

    // 奶白弯月（闭合双贝塞尔弧）
    if let Some(moon) = crescent_moon_path(moon_cx, moon_cy, 10.6, p * 0.14 - 0.07) {
        cv.fill(&moon, rgba(moon_fill, (242.0 * env) as u8), t);
        cv.stroke(&moon, rgba(moon_rim, (165.0 * env) as u8), 1.05, t);
    }

    // 三颗错峰轻闪烁微星
    let stars = [
        (10.5f32, -8.8f32, 3.8f32, star_gold, 0.0f32),
        (13.2, 2.2, 2.9, star_cool, 0.33),
        (5.6, 10.6, 2.5, star_gold, 0.66),
    ];
    for (bx, by, base_r, hex, offset) in stars {
        let tw = 0.48 + 0.52 * ((p + offset) * TAU).cos().abs();
        let r = base_r * (0.76 + 0.30 * tw);
        let sy = by + bob * 0.55;
        if let Some(star) = sparkle_path(bx, sy, r, r * 0.34) {
            cv.fill(
                &star,
                rgba(hex, (235.0 * env * (0.55 + 0.45 * tw)) as u8),
                t,
            );
            cv.stroke(&star, rgba(moon_rim, (115.0 * env * tw) as u8), 0.55, t);
        }
    }
}

fn crescent_moon_path(cx: f32, cy: f32, r: f32, tilt: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let (cs, sn) = (tilt.cos(), tilt.sin());
    let rot = |lx: f32, ly: f32| (cx + lx * cs - ly * sn, cy + lx * sn + ly * cs);

    let (x0, y0) = rot(r * 0.32, -r * 0.96);
    let (oc1x, oc1y) = rot(-r * 1.18, -r * 0.62);
    let (oc2x, oc2y) = rot(-r * 1.18, r * 0.62);
    let (x1, y1) = rot(r * 0.32, r * 0.96);
    let (ic1x, ic1y) = rot(-r * 0.38, r * 0.56);
    let (ic2x, ic2y) = rot(-r * 0.38, -r * 0.56);

    pb.move_to(x0, y0);
    pb.cubic_to(oc1x, oc1y, oc2x, oc2y, x1, y1);
    pb.cubic_to(ic1x, ic1y, ic2x, ic2y, x0, y0);
    pb.close();
    pb.finish()
}

fn sparkle_path(cx: f32, cy: f32, outer: f32, inner: f32) -> Option<Path> {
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
    fn wind_down_glow_guards_non_positive_and_non_finite_inputs() {
        let cases = [
            (
                WindDownGlowSpec::new(WindDownGlowMode::Nap, 0.3).with_intensity(0.0),
                (48.0, 48.0),
            ),
            (
                WindDownGlowSpec::new(WindDownGlowMode::Goodnight, 0.4).with_intensity(-0.3),
                (48.0, 48.0),
            ),
            (
                WindDownGlowSpec::new(WindDownGlowMode::Nap, f32::NAN),
                (48.0, 48.0),
            ),
            (
                WindDownGlowSpec::new(WindDownGlowMode::Goodnight, f32::INFINITY),
                (48.0, 48.0),
            ),
            (
                WindDownGlowSpec::new(WindDownGlowMode::Nap, 0.2).with_intensity(f32::NEG_INFINITY),
                (48.0, 48.0),
            ),
            (
                WindDownGlowSpec::new(WindDownGlowMode::Goodnight, 0.5),
                (f32::NAN, 48.0),
            ),
            (
                WindDownGlowSpec::new(WindDownGlowMode::Nap, 0.5),
                (48.0, f32::NEG_INFINITY),
            ),
        ];
        for (spec, anchor) in cases {
            let mut cv = Canvas::new(96, 96, 2.0).unwrap();
            assert!(!draw_wind_down_glow(&mut cv, spec, anchor));
            assert!(cv.into_frame().diagnostics().empty);
        }
    }

    #[test]
    fn wind_down_glow_modes_are_distinct_and_evolve_across_phases() {
        let mut mode_frames = Vec::new();
        for mode in WindDownGlowMode::ALL {
            let mut phase_frames = Vec::new();
            for p in [0.0f32, 0.35, 0.7, 1.0] {
                let mut cv = Canvas::new(96, 96, 2.0).unwrap();
                assert!(draw_wind_down_glow(
                    &mut cv,
                    WindDownGlowSpec::new(mode, p),
                    (48.0, 48.0)
                ));
                let frame = cv.into_frame();
                assert_premul_and_unclipped(&frame, &format!("WindDownGlow::{mode:?} p={p}"));
                phase_frames.push(frame);
            }
            assert_ne!(phase_frames[0].rgba, phase_frames[1].rgba);
            assert_ne!(phase_frames[1].rgba, phase_frames[2].rgba);
            assert_ne!(phase_frames[2].rgba, phase_frames[3].rgba);
            mode_frames.push(phase_frames);
        }

        // 午间小憩与晚安仪式像素必须显著区分
        let diff_bytes = mode_frames[0][1]
            .rgba
            .iter()
            .zip(mode_frames[1][1].rgba.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            diff_bytes > 500,
            "Nap 与 Goodnight 应存在显著像素区分，实际差异字节：{diff_bytes}"
        );

        // 有限越界 phase 自动钳位并与端点一致
        let mut cv_low = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_wind_down_glow(
            &mut cv_low,
            WindDownGlowSpec::new(WindDownGlowMode::Goodnight, -0.4),
            (48.0, 48.0)
        ));
        assert_eq!(cv_low.into_frame().rgba, mode_frames[1][0].rgba);

        let mut cv_high = Canvas::new(96, 96, 2.0).unwrap();
        assert!(draw_wind_down_glow(
            &mut cv_high,
            WindDownGlowSpec::new(WindDownGlowMode::Goodnight, 1.6),
            (48.0, 48.0)
        ));
        assert_eq!(cv_high.into_frame().rgba, mode_frames[1][3].rgba);
    }
}
