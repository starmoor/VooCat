//! 克制氛围情绪粒子原语：打盹漂浮 `Zzz`、开心小爱心与音符、深夜月牙星点与清晨暖金微光。

use std::f32::consts::{PI, TAU};

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::super::rgba;

/// 氛围情绪粒子种类（所有粒子均克制留白，不遮挡猫身主轮廓与上方气泡区）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbientKind {
    /// 打盹/睡觉漂浮 `Zzz`（柔和渐大上浮淡出）。
    SleepZzz,
    /// 开心/踩奶/咕噜飘出的小爱心与轻快音符。
    HappyHearts,
    /// 深夜静谧微光小月牙与呼吸星点。
    NightMoon,
    /// 清晨暖金微光粒子与柔和十字星芒。
    MorningGlow,
}

/// 氛围情绪粒子绘制参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientFxStyle {
    /// 氛围粒子种类。
    pub kind: AmbientKind,
    /// 归一化周期相位（任意有限值，内部自动取小数循环）。
    pub phase: f32,
    /// 整体可见度倍率（`0.0..=1.0`，`<= 0.005` 时不绘制）。
    pub intensity: f32,
    /// 粒子漂浮基准锚点（192×192 猫逻辑画布坐标，自动夹在安全边距内）。
    pub anchor: (f32, f32),
}

impl AmbientFxStyle {
    /// 按种类与相位构造默认锚点（猫头右上方安全区，不侵入气泡区）的氛围粒子样式。
    pub const fn new(kind: AmbientKind, phase: f32) -> Self {
        Self {
            kind,
            phase,
            intensity: 1.0,
            anchor: (152.0, 44.0),
        }
    }

    /// 自定义粒子锚点。
    pub const fn with_anchor(mut self, anchor: (f32, f32)) -> Self {
        self.anchor = anchor;
        self
    }
}

/// 在画布 `origin` 偏移处绘制温润克制的氛围情绪粒子。
///
/// 任何关键浮点参数为非有限值或强度过低时安全返回 `false` 且不绘制。
pub fn draw_ambient_fx(cv: &mut Canvas, style: AmbientFxStyle, origin: (f32, f32)) -> bool {
    if !is_finite_pair(style.anchor)
        || !is_finite_pair(origin)
        || !style.phase.is_finite()
        || !style.intensity.is_finite()
        || style.intensity <= 0.005
    {
        return false;
    }
    let phase = style.phase.rem_euclid(1.0);
    let alpha = style.intensity.clamp(0.0, 1.0);
    // 将锚点收束在猫画布安全区内（y >= 24 保证漂浮粒子绝不侵入上方气泡区）
    let ax = style.anchor.0.clamp(28.0, 164.0);
    let ay = style.anchor.1.clamp(24.0, 140.0);
    let t = Transform::from_translate(origin.0, origin.1);

    match style.kind {
        AmbientKind::SleepZzz => draw_sleep_zzz(cv, (ax, ay), phase, alpha, t),
        AmbientKind::HappyHearts => draw_happy_hearts(cv, (ax, ay), phase, alpha, t),
        AmbientKind::NightMoon => draw_night_moon(cv, (ax, ay), phase, alpha, t),
        AmbientKind::MorningGlow => draw_morning_glow(cv, (ax, ay), phase, alpha, t),
    }
    true
}

/// 打盹/睡觉漂浮 `Zzz`：3 枚错峰上浮、柔和渐大并渐隐的圆润 `Z` 字母。
fn draw_sleep_zzz(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    for (idx, offset) in [0.0f32, 0.33, 0.66].into_iter().enumerate() {
        let u = (phase + offset).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let drift_x = (u * TAU + idx as f32).sin() * 4.5 + u * 8.0;
        let drift_y = -u * 26.0;
        let x = (ax - 12.0 + drift_x).clamp(16.0, 176.0);
        let y = (ay + 18.0 + drift_y).clamp(12.0, 176.0);
        let size = 4.2 + 3.4 * u;
        let mut pb = PathBuilder::new();
        pb.move_to(x - size, y - size * 0.65);
        pb.line_to(x + size, y - size * 0.65);
        pb.line_to(x - size, y + size * 0.65);
        pb.line_to(x + size, y + size * 0.65);
        if let Some(z) = pb.finish() {
            cv.stroke(&z, rgba(0x5B_4A_3F, (175.0 * fade) as u8), 3.0, t);
            cv.stroke(&z, rgba(0xF6_EE_E6, (225.0 * fade) as u8), 1.45, t);
        }
    }
}

/// 开心/踩奶/咕噜：2 枚珊瑚粉/蜜桃粉小爱心 + 1 枚暖金轻快八分音符。
fn draw_happy_hearts(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    let hearts = [
        (0.0f32, -14.0f32, 5.4f32, 0xFF_7F_8E_u32),
        (0.48, 8.0, 4.4, 0xFF_A2_8A),
    ];
    for (offset, ox, base_r, hex) in hearts {
        let u = (phase + offset).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let sway = (u * TAU).sin() * 4.0;
        let cx = (ax + ox + sway).clamp(16.0, 176.0);
        let cy = (ay + 16.0 - u * 24.0).clamp(14.0, 176.0);
        let r = base_r * (0.82 + 0.28 * (u * PI).sin());
        if let Some(heart) = heart_path(cx, cy, r) {
            cv.fill(&heart, rgba(hex, (220.0 * fade) as u8), t);
            cv.stroke(&heart, rgba(0x6E_3B_38, (150.0 * fade) as u8), 1.2, t);
        }
    }

    // 轻快暖金八分音符
    let nu = (phase + 0.24).rem_euclid(1.0);
    let nfade = envelope(nu) * alpha;
    if nfade > 0.02 {
        let nx = (ax - 2.0 + (nu * TAU).cos() * 3.5).clamp(18.0, 174.0);
        let ny = (ay + 14.0 - nu * 22.0).clamp(16.0, 174.0);
        let gold = rgba(0xF5_B9_42, (230.0 * nfade) as u8);
        let edge = rgba(0x6A_48_20, (165.0 * nfade) as u8);
        if let Some(head) = canvas::oval(nx - 3.6, ny - 1.4, nx + 2.4, ny + 3.4) {
            cv.fill(&head, gold, t);
            cv.stroke(&head, edge, 1.1, t);
        }
        let mut stem = PathBuilder::new();
        stem.move_to(nx + 1.8, ny + 0.5);
        stem.line_to(nx + 1.8, ny - 10.5);
        stem.quad_to(nx + 7.5, ny - 9.0, nx + 6.4, ny - 4.2);
        if let Some(st) = stem.finish() {
            cv.stroke(&st, edge, 2.5, t);
            cv.stroke(&st, gold, 1.35, t);
        }
    }
}

/// 深夜静谧：1 枚柔和奶油金弯月牙 + 3 颗呼吸闪烁四角星点。
fn draw_night_moon(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    let breath = 0.78 + 0.22 * (phase * TAU).sin();
    let mx = (ax - 6.0).clamp(22.0, 170.0);
    let my = (ay + 2.0 + (phase * TAU).cos() * 2.0).clamp(20.0, 168.0);

    // 柔和月晕
    if let Some(halo) = PathBuilder::from_circle(mx, my, 13.5) {
        cv.fill(&halo, rgba(0xFF_E6_9A, (44.0 * breath * alpha) as u8), t);
    }
    // 弯月牙（由两段贝塞尔弧拼出优雅新月轮廓）
    let mut moon = PathBuilder::new();
    moon.move_to(mx + 3.5, my - 8.5);
    moon.cubic_to(mx - 8.0, my - 7.5, mx - 8.5, my + 7.5, mx + 3.5, my + 8.5);
    moon.cubic_to(mx - 2.2, my + 4.8, mx - 2.2, my - 4.8, mx + 3.5, my - 8.5);
    moon.close();
    if let Some(mp) = moon.finish() {
        cv.fill(&mp, rgba(0xFF_E4_8A, (235.0 * alpha) as u8), t);
        cv.stroke(&mp, rgba(0x785E32, (160.0 * alpha) as u8), 1.25, t);
    }

    // 3 颗错峰呼吸闪烁星点
    for (ox, oy, r, shift) in [
        (-16.0, -8.0, 4.2, 0.0f32),
        (13.0, -5.0, 3.4, 0.35),
        (10.0, 11.0, 2.8, 0.70),
    ] {
        let tw = (0.45 + 0.55 * ((phase + shift) * TAU).sin().abs()) * alpha;
        let sx = (mx + ox).clamp(14.0, 178.0);
        let sy = (my + oy).clamp(12.0, 178.0);
        if let Some(star) = sparkle_path(sx, sy, r * (0.85 + 0.2 * tw), r * 0.34) {
            cv.fill(&star, rgba(0xFF_F4_C2, (230.0 * tw) as u8), t);
        }
    }
}

/// 清晨暖金微光：错落漂浮的暖琥珀柔光微粒 + 2 枚细洁晨光星芒。
fn draw_morning_glow(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    let motes = [
        (-18.0f32, 12.0f32, 4.4f32, 0.0f32),
        (-4.0, 18.0, 3.4, 0.22),
        (11.0, 14.0, 4.0, 0.46),
        (-10.0, 4.0, 2.8, 0.68),
        (16.0, 6.0, 3.0, 0.85),
    ];
    for (ox, oy, r, shift) in motes {
        let u = (phase + shift).rem_euclid(1.0);
        let fade = envelope(u) * alpha;
        if fade <= 0.02 {
            continue;
        }
        let cx = (ax + ox + (u * TAU).sin() * 3.0).clamp(14.0, 178.0);
        let cy = (ay + oy - u * 18.0).clamp(12.0, 178.0);
        if let Some(halo) = PathBuilder::from_circle(cx, cy, r * 2.1) {
            cv.fill(&halo, rgba(0xFF_CF_6E, (55.0 * fade) as u8), t);
        }
        if let Some(core) = PathBuilder::from_circle(cx, cy, r * 0.72) {
            cv.fill(&core, rgba(0xFF_F2_BD, (220.0 * fade) as u8), t);
        }
    }

    for (ox, oy, r, shift) in [(-12.0, -4.0, 4.6, 0.15f32), (8.0, -7.0, 3.8, 0.62)] {
        let tw = (0.4 + 0.6 * ((phase + shift) * TAU).sin().abs()) * alpha;
        let sx = (ax + ox).clamp(14.0, 178.0);
        let sy = (ay + oy).clamp(12.0, 178.0);
        if let Some(star) = sparkle_path(sx, sy, r, r * 0.30) {
            cv.fill(&star, rgba(0xFF_E6_92, (225.0 * tw) as u8), t);
        }
    }
}

/// 柔和入场/上浮/淡出包络（首尾自然归零，中间平稳舒展）。
fn envelope(u: f32) -> f32 {
    if u < 0.20 {
        u / 0.20
    } else if u > 0.72 {
        ((1.0 - u) / 0.28).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn heart_path(cx: f32, cy: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy + r * 0.95);
    pb.cubic_to(
        cx - r * 1.25,
        cy + r * 0.15,
        cx - r * 1.15,
        cy - r * 0.95,
        cx,
        cy - r * 0.32,
    );
    pb.cubic_to(
        cx + r * 1.15,
        cy - r * 0.95,
        cx + r * 1.25,
        cy + r * 0.15,
        cx,
        cy + r * 0.95,
    );
    pb.close();
    pb.finish()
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
    fn ambient_fx_guards_invalid_inputs_and_zero_intensity() {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        assert!(!draw_ambient_fx(
            &mut cv,
            AmbientFxStyle::new(AmbientKind::SleepZzz, f32::NAN),
            (0.0, 0.0),
        ));
        assert!(!draw_ambient_fx(
            &mut cv,
            AmbientFxStyle {
                intensity: 0.0,
                ..AmbientFxStyle::new(AmbientKind::HappyHearts, 0.4)
            },
            (0.0, 0.0),
        ));
        assert!(!draw_ambient_fx(
            &mut cv,
            AmbientFxStyle::new(AmbientKind::NightMoon, 0.3).with_anchor((f32::INFINITY, 40.0)),
            (0.0, 0.0),
        ));
        assert_eq!(count_opaque(cv), 0);
    }

    #[test]
    fn all_four_ambient_kinds_render_and_animate_within_safe_bounds() {
        for kind in [
            AmbientKind::SleepZzz,
            AmbientKind::HappyHearts,
            AmbientKind::NightMoon,
            AmbientKind::MorningGlow,
        ] {
            let mut cv_a = Canvas::new(192, 192, 1.0).unwrap();
            let mut cv_b = Canvas::new(192, 192, 1.0).unwrap();
            assert!(draw_ambient_fx(
                &mut cv_a,
                AmbientFxStyle::new(kind, 0.20),
                (0.0, 0.0)
            ));
            assert!(draw_ambient_fx(
                &mut cv_b,
                AmbientFxStyle::new(kind, 0.65),
                (0.0, 0.0)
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
