//! 鱼形铭牌的输入光标、落字金色火花碎屑与退格金属屑特效绘制。

use std::f32::consts::TAU;

use tiny_skia::{PathBuilder, Transform};

use super::super::{circle, four_point_star, line};
use super::{CARET_BOT_Y, CARET_TOP_Y};
use crate::{
    canvas::{self, Canvas},
    cat::rgba,
};

/// 在基线横槽上方绘制柔和清晰的输入光标竖线（带微弱亮金描边保证对比度）。
pub(super) fn draw_caret(cv: &mut Canvas, x: f32, t: Transform) {
    if let Some(hi) = line((x + 0.7, CARET_TOP_Y), (x + 0.7, CARET_BOT_Y)) {
        cv.stroke(&hi, rgba(0xFF_F8_D2, 165), 1.3, t);
    }
    if let Some(caret) = line((x, CARET_TOP_Y), (x, CARET_BOT_Y)) {
        cv.stroke(&caret, rgba(0x5E_37_08, 225), 1.5, t);
    }
}

/// 新字砸入铭牌时的金色光环、四角星火花与飞溅金色碎屑粒子。
pub(super) fn draw_engrave_sparks(cv: &mut Canvas, heart: (f32, f32), engrave: f32, t: Transform) {
    let fade = ((1.0 - engrave) * 255.0).clamp(0.0, 255.0) as u8;
    if let Some(ring) = circle(heart, 3.0 + 13.5 * engrave) {
        cv.stroke(&ring, rgba(0xFF_F2_A6, (fade as f32 * 0.72) as u8), 1.8, t);
    }
    for n in 0..4 {
        let angle = (n as f32 + 0.25) * TAU / 4.0;
        let dist = 5.0 + 15.0 * engrave;
        let sx = heart.0 + angle.cos() * dist;
        let sy = heart.1 + angle.sin() * dist;
        if let Some(star) = four_point_star(sx, sy, 3.3 * (1.0 - engrave), 0.35) {
            cv.fill(&star, rgba(0xFF_F2_A0, fade), t);
        }
    }
    // 6 粒确定性金色刻刀碎屑沿抛物线迸溅
    for i in 0..6 {
        let angle = (i as f32 + 0.15) * TAU / 6.0 - 0.35;
        let speed = 13.0 + (i % 3) as f32 * 4.5;
        let px = heart.0 + angle.cos() * speed * engrave;
        let py = heart.1 + angle.sin() * speed * engrave + 7.5 * engrave * engrave;
        let r = (1.65 - 0.85 * engrave).max(0.55);
        if let Some(chip) = canvas::oval(px - r * 1.35, py - r * 0.7, px + r * 1.35, py + r * 0.7) {
            let col = if i % 2 == 0 {
                rgba(0xFF_E2_68, fade)
            } else {
                rgba(0xFF_F7_C2, fade)
            };
            cv.fill(&chip, col, t);
        }
    }
}

/// 退格抹掉末尾字符时扬起的金属屑与轻拭微光（确定性时间参数 `erase: 0..1`）。
pub(super) fn draw_erase_shavings(cv: &mut Canvas, origin: (f32, f32), erase: f32, t: Transform) {
    let fade = ((1.0 - erase) * 240.0).clamp(0.0, 240.0) as u8;
    if fade <= 4 {
        return;
    }
    // 轻拭划痕高光
    if let Some(swish) = line(
        (origin.0 - 5.0 * (1.0 - erase), origin.1 - 4.0),
        (origin.0 + 4.0 + 6.0 * erase, origin.1 + 4.0),
    ) {
        cv.stroke(&swish, rgba(0xFF_F4_C8, (fade as f32 * 0.55) as u8), 1.6, t);
    }
    // 6 片细小金属屑向右上方轻扬后受重力散落
    let specs: [(f32, f32, f32); 6] = [
        (8.0, -10.5, 1.7),
        (14.0, -7.0, 1.4),
        (5.0, -14.0, 1.3),
        (-4.5, -9.5, 1.5),
        (11.5, -3.5, 1.2),
        (-1.5, -12.0, 1.1),
    ];
    for (idx, (vx, vy, size)) in specs.into_iter().enumerate() {
        let px = origin.0 + vx * erase;
        let py = origin.1 + vy * erase + 12.0 * erase * erase;
        let s = size * (1.0 - 0.35 * erase);
        let mut pb = PathBuilder::new();
        pb.move_to(px - s * 1.2, py);
        pb.line_to(px, py - s * 0.75);
        pb.line_to(px + s * 1.2, py + s * 0.25);
        pb.line_to(px - s * 0.2, py + s * 0.85);
        pb.close();
        if let Some(flake) = pb.finish() {
            let col = if idx % 2 == 0 {
                rgba(0xF6_E3_A8, fade)
            } else {
                rgba(0xD8_C4_96, fade)
            };
            cv.fill(&flake, col, t);
        }
    }
}
