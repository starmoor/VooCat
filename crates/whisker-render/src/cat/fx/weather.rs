//! 桌面微天气视觉层原语（ID-51）：斜角暖金光束 `Sunbeam`、纤细斜雨丝与水花涟漪 `Rain`、轻柔飘雪 `Snow` 与旋落秋叶 `Leaves`。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 桌面微天气视觉种类（克制留白，严守猫画布安全区，不侵入上方气泡区亦不遮挡猫脸）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherFxKind {
    /// 斜角暖金微光光束与轻浮尘光点。
    Sunbeam,
    /// 纤细半透明斜雨丝与猫脚边零星小水花涟漪。
    Rain,
    /// 轻柔大小错落飘雪花（含微弱左右摆动）。
    Snow,
    /// 两三片暖橙/金黄秋叶轻旋飘落。
    Leaves,
}

/// 桌面微天气视觉绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherFxStyle {
    /// 微天气视觉种类。
    pub kind: WeatherFxKind,
    /// 归一化周期相位（任意有限值，内部自动取小数循环）。
    pub phase: f32,
    /// 整体可见度倍率（`0.0..=1.0`，`<= 0.005` 时静默不绘制）。
    pub intensity: f32,
}

impl WeatherFxStyle {
    /// 按微天气种类与相位构造默认克制强度的样式。
    pub const fn new(kind: WeatherFxKind, phase: f32) -> Self {
        Self {
            kind,
            phase,
            intensity: 0.85,
        }
    }

    /// 设置整体可见度倍率（`0.0..=1.0`）。
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }
}

/// 在画布 `origin` 偏移处绘制诗意克制的桌面微天气视觉层（覆盖 `192×192` 猫逻辑画布安全区）。
///
/// 任何关键浮点参数非有限或强度过低时安全返回 `false` 且不绘制。
pub fn draw_weather_fx(cv: &mut Canvas, style: WeatherFxStyle, origin: (f32, f32)) -> bool {
    if !origin.0.is_finite()
        || !origin.1.is_finite()
        || !style.phase.is_finite()
        || !style.intensity.is_finite()
        || style.intensity <= 0.005
    {
        return false;
    }
    let phase = style.phase.rem_euclid(1.0);
    let alpha = style.intensity.clamp(0.0, 1.0);
    let t = Transform::from_translate(origin.0, origin.1);

    match style.kind {
        WeatherFxKind::Sunbeam => draw_sunbeam(cv, phase, alpha, t),
        WeatherFxKind::Rain => draw_rain(cv, phase, alpha, t),
        WeatherFxKind::Snow => draw_snow(cv, phase, alpha, t),
        WeatherFxKind::Leaves => draw_leaves(cv, phase, alpha, t),
    }
    true
}

/// 暖金斜角光束 + 轻浮尘光点（光束保持低透明度柔光，不盖住猫轮廓）。
fn draw_sunbeam(cv: &mut Canvas, phase: f32, alpha: f32, t: Transform) {
    let breath = 0.82 + 0.18 * (phase * TAU).sin();
    let beams = [
        (
            (14.0f32, 12.0f32),
            (56.0, 12.0),
            (144.0, 154.0),
            (96.0, 154.0),
            34.0f32,
        ),
        (
            (64.0, 12.0),
            (88.0, 12.0),
            (168.0, 148.0),
            (142.0, 152.0),
            22.0,
        ),
    ];
    for (p0, p1, p2, p3, base_a) in beams {
        let mut pb = PathBuilder::new();
        pb.move_to(p0.0, p0.1);
        pb.line_to(p1.0, p1.1);
        pb.line_to(p2.0, p2.1);
        pb.line_to(p3.0, p3.1);
        pb.close();
        if let Some(shaft) = pb.finish() {
            cv.fill(&shaft, rgba(0xFF_DC_7A, (base_a * breath * alpha) as u8), t);
        }
    }

    // 5 颗轻浮尘光点沿斜光缓缓呼吸漂浮
    let motes = [
        (36.0f32, 32.0f32, 3.0f32, 0.00f32),
        (58.0, 56.0, 2.4, 0.21),
        (78.0, 34.0, 2.8, 0.44),
        (114.0, 118.0, 2.6, 0.67),
        (146.0, 134.0, 3.2, 0.84),
    ];
    for (bx, by, r, shift) in motes {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let cx = (bx + u * 14.0 + (u * TAU).sin() * 2.5).clamp(14.0, 178.0);
        let cy = (by + u * 18.0).clamp(14.0, 168.0);
        if let Some(halo) = PathBuilder::from_circle(cx, cy, r * 2.1) {
            cv.fill(&halo, rgba(0xFF_D6_6A, (56.0 * fade) as u8), t);
        }
        if let Some(core) = PathBuilder::from_circle(cx, cy, r * 0.72) {
            cv.fill(&core, rgba(0xFF_F7_D4, (225.0 * fade) as u8), t);
        }
    }
}

/// 纤细半透明斜雨丝（分列左右两侧避开猫脸核心区）与脚边零星水花涟漪。
fn draw_rain(cv: &mut Canvas, phase: f32, alpha: f32, t: Transform) {
    let streaks = [
        (24.0f32, 16.0f32, 18.0f32, 0.00f32),
        (44.0, 22.0, 15.0, 0.34),
        (32.0, 58.0, 14.0, 0.68),
        (152.0, 18.0, 17.0, 0.16),
        (168.0, 36.0, 15.0, 0.52),
        (146.0, 62.0, 14.0, 0.82),
        (174.0, 74.0, 13.0, 0.25),
    ];
    for (bx, by, len, shift) in streaks {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let drop_y = u * 64.0;
        let x0 = (bx - drop_y * 0.18).clamp(12.0, 180.0);
        let y0 = (by + drop_y).clamp(14.0, 146.0);
        let x1 = (x0 - len * 0.22).clamp(10.0, 180.0);
        let y1 = (y0 + len).clamp(18.0, 154.0);
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(line) = pb.finish() {
            cv.stroke(&line, rgba(0x6D_96_B8, (135.0 * fade) as u8), 2.1, t);
            cv.stroke(&line, rgba(0xD8_EE_FF, (195.0 * fade) as u8), 1.05, t);
        }
    }

    // 脚边 3 处轻柔小水花涟漪
    let ripples = [
        (34.0f32, 152.0f32, 0.10f32),
        (154.0, 150.0, 0.48),
        (168.0, 155.0, 0.78),
    ];
    for (rx, ry, shift) in ripples {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = (1.0 - u).clamp(0.0, 1.0) * alpha;
        if fade <= 0.05 {
            continue;
        }
        let w = 4.0 + 11.0 * u;
        let h = 1.4 + 3.0 * u;
        if let Some(ring) = canvas::oval(rx - w, ry - h, rx + w, ry + h) {
            cv.stroke(&ring, rgba(0x88_B8_DC, (175.0 * fade) as u8), 1.35, t);
        }
        if u < 0.35 {
            let splash = 1.0 - u / 0.35;
            if let Some(dot) = PathBuilder::from_circle(rx, ry - 3.5 * u * 3.0, 1.4) {
                cv.fill(&dot, rgba(0xDC_F0_FF, (195.0 * splash * alpha) as u8), t);
            }
        }
    }
}

/// 轻柔大小错落飘雪花（微弱左右摆动，外缘淡蓝灰勾边以兼容浅深色桌面）。
fn draw_snow(cv: &mut Canvas, phase: f32, alpha: f32, t: Transform) {
    let flakes = [
        (26.0f32, 16.0f32, 4.0f32, 0.00f32, true),
        (48.0, 26.0, 2.6, 0.24, false),
        (34.0, 72.0, 3.2, 0.56, false),
        (148.0, 18.0, 4.2, 0.14, true),
        (168.0, 40.0, 2.8, 0.42, false),
        (156.0, 82.0, 3.6, 0.72, true),
        (22.0, 110.0, 2.5, 0.88, false),
        (172.0, 114.0, 2.4, 0.31, false),
    ];
    for (bx, by, r, shift, crystal) in flakes {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let sway = (u * TAU + shift * TAU).sin() * 6.5;
        let cx = (bx + sway).clamp(14.0, 178.0);
        let cy = (by + u * 54.0).clamp(14.0, 164.0);
        if crystal {
            draw_snow_crystal(cv, (cx, cy), r, fade, t);
        } else if let Some(dot) = PathBuilder::from_circle(cx, cy, r) {
            cv.fill(&dot, rgba(0x88_A6_C4, (95.0 * fade) as u8), t);
            if let Some(inner) = PathBuilder::from_circle(cx, cy, r * 0.78) {
                cv.fill(&inner, rgba(0xF6_FA_FF, (235.0 * fade) as u8), t);
            }
        }
    }
}

fn draw_snow_crystal(cv: &mut Canvas, center: (f32, f32), r: f32, fade: f32, t: Transform) {
    let (cx, cy) = center;
    let mut pb = PathBuilder::new();
    for k in 0..3 {
        let ang = k as f32 * PI / 3.0;
        let dx = ang.cos() * r;
        let dy = ang.sin() * r;
        pb.move_to(cx - dx, cy - dy);
        pb.line_to(cx + dx, cy + dy);
    }
    if let Some(star) = pb.finish() {
        cv.stroke(&star, rgba(0x7B_9A_B8, (145.0 * fade) as u8), 2.3, t);
        cv.stroke(&star, rgba(0xF8_FC_FF, (240.0 * fade) as u8), 1.15, t);
    }
}

/// 三片暖橙/金黄秋叶轻旋飘落（带叶脉与暖棕细边，分布于左右外侧不遮挡猫脸）。
fn draw_leaves(cv: &mut Canvas, phase: f32, alpha: f32, t: Transform) {
    let leaves = [
        (32.0f32, 20.0f32, 7.6f32, 0.05f32, 0xE8_7B_35_u32),
        (158.0, 24.0, 7.2, 0.38, 0xF0_AF_3E),
        (146.0, 74.0, 6.4, 0.71, 0xD6_5B_38),
    ];
    for (bx, by, size, shift, hex) in leaves {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let sway = (u * TAU * 1.2 + shift * 5.0).sin() * 10.0;
        let cx = (bx + sway).clamp(18.0, 174.0);
        let cy = (by + u * 62.0).clamp(18.0, 162.0);
        let tilt = ((u * TAU + shift * 4.0).cos() * 38.0) + u * 50.0;
        let lt = Transform::from_rotate(tilt)
            .post_translate(cx, cy)
            .post_concat(t);

        let mut leaf = PathBuilder::new();
        leaf.move_to(-size, 0.0);
        leaf.quad_to(0.0, -size * 0.72, size, 0.0);
        leaf.quad_to(0.0, size * 0.72, -size, 0.0);
        leaf.close();
        if let Some(lp) = leaf.finish() {
            cv.fill(&lp, rgba(hex, (230.0 * fade) as u8), lt);
            cv.stroke(&lp, rgba(0x6E_3A_1E, (175.0 * fade) as u8), 1.3, lt);
        }

        let mut vein = PathBuilder::new();
        vein.move_to(-size * 1.15, 0.0);
        vein.line_to(size * 0.72, 0.0);
        if let Some(vp) = vein.finish() {
            cv.stroke(&vp, rgba(0x78_40_20, (165.0 * fade) as u8), 1.0, lt);
        }
    }
}

/// 柔和入场/飘落/淡出包络（首尾自然归零，避免循环跳变）。
fn envelope(u: f32) -> f32 {
    if u < 0.16 {
        u / 0.16
    } else if u > 0.78 {
        ((1.0 - u) / 0.22).clamp(0.0, 1.0)
    } else {
        1.0
    }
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
    fn weather_fx_guards_invalid_inputs_and_zero_intensity() {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        assert!(!draw_weather_fx(
            &mut cv,
            WeatherFxStyle::new(WeatherFxKind::Rain, f32::NAN),
            (0.0, 0.0),
        ));
        assert!(!draw_weather_fx(
            &mut cv,
            WeatherFxStyle::new(WeatherFxKind::Snow, 0.3).with_intensity(0.0),
            (0.0, 0.0),
        ));
        assert!(!draw_weather_fx(
            &mut cv,
            WeatherFxStyle::new(WeatherFxKind::Leaves, 0.4),
            (f32::INFINITY, 0.0),
        ));
        assert_eq!(count_opaque(cv), 0);
    }

    #[test]
    fn all_four_weather_kinds_render_unclipped_and_animate() {
        for kind in [
            WeatherFxKind::Sunbeam,
            WeatherFxKind::Rain,
            WeatherFxKind::Snow,
            WeatherFxKind::Leaves,
        ] {
            let mut cv_a = Canvas::new(192, 192, 1.0).unwrap();
            let mut cv_b = Canvas::new(192, 192, 1.0).unwrap();
            assert!(draw_weather_fx(
                &mut cv_a,
                WeatherFxStyle::new(kind, 0.18),
                (0.0, 0.0),
            ));
            assert!(draw_weather_fx(
                &mut cv_b,
                WeatherFxStyle::new(kind, 0.62),
                (0.0, 0.0),
            ));
            let fa = cv_a.into_frame();
            let fb = cv_b.into_frame();
            let diag = fa.diagnostics();
            assert!(!diag.empty, "{kind:?} 应产生可见像素");
            assert!(!diag.is_clipped, "{kind:?} 不应裁切画布边缘");
            assert_ne!(fa.rgba, fb.rgba, "{kind:?} 随相位变化应呈现动画差异");
        }
    }
}
