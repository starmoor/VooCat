//! 开箱包裹的落地扬尘、红色爪印与猫星寄出便签细节绘制。

use tiny_skia::Transform;

use super::{CX, GROUND, circle, line};
use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
    text::{self, Font},
};

/// 落地扬起的灰。`amount` 是浓度，从 1 往 0 走，越走越散越大。
pub(super) fn draw_dust(cv: &mut Canvas, t: Transform, amount: f32) -> Option<()> {
    if amount <= 0.0 {
        return Some(());
    }
    let spread = 1.0 - amount;
    let alpha = (amount * 105.0) as u8;
    for side in [-1.0, 1.0] {
        // 两团一大一小，贴着箱底两侧往外摊。灰是扁的，越散越扁越淡。
        for (reach, r) in [(56.0, 6.0), (72.0, 4.5)] {
            let x = CX + side * (reach + 9.0 * spread);
            let r = r + 5.0 * spread;
            let puff = canvas::oval(
                x - r * 1.5,
                GROUND - 3.0 - r * 0.7 - 3.0 * spread,
                x + r * 1.5,
                GROUND - 3.0 + r * 0.7 - 3.0 * spread,
            )?;
            cv.fill(&puff, rgba(0xE2_D8_C6, alpha), t);
        }
    }
    Some(())
}

/// 一枚红色爪印，掌心在 `at`。印在箱子正面，像盖上去的戳。
pub(super) fn draw_paw(cv: &mut Canvas, at: (f32, f32), t: Transform) -> Option<()> {
    let ink = rgb(0xD2_52_4A);
    let pad = canvas::oval(at.0 - 11.0, at.1 - 5.0, at.0 + 11.0, at.1 + 10.0)?;
    cv.fill(&pad, ink, t);
    for (dx, dy, r) in [
        (-13.0, -12.0, 4.5),
        (-4.5, -17.0, 5.0),
        (4.5, -17.0, 5.0),
        (13.0, -12.0, 4.5),
    ] {
        if let Some(toe) = circle((at.0 + dx, at.1 + dy), r) {
            cv.fill(&toe, ink, t);
        }
    }
    Some(())
}

/// 贴在箱面左下角的猫星寄出便签，展示品种与年龄；无字体时用两道短横线占位。
pub(super) fn draw_shipping_note(
    cv: &mut Canvas,
    look: &Look,
    note: Option<(&Font, &str)>,
    whole: Transform,
) -> Option<()> {
    let t = canvas::rotate_about((60.0, 129.5), -5.0).post_concat(whole);
    let paper = canvas::rounded_rect(34.0, 114.0, 86.0, 145.0, 2.5)?;
    cv.outlined(&paper, rgb(0xFF_F4_D2), look.outline, 1.5, t);
    if let Some(pin) = canvas::rounded_rect(51.0, 111.0, 69.0, 116.5, 1.0) {
        cv.fill(&pin, rgba(0xF0_9E_8C, 210), t);
    }
    if let Some((font, words)) = note.filter(|(_, s)| !s.trim().is_empty()) {
        let rows: Vec<&str> = words
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(2)
            .collect();
        let step = if rows.len() > 1 { 11.0 } else { 0.0 };
        let top_y = 130.0 - step * 0.5;
        for (i, row) in rows.iter().enumerate() {
            let sz = if row.chars().count() > 3 { 7.5 } else { 9.0 };
            let laid = text::layout(font, sz, row, 46.0);
            text::draw_t(
                cv,
                font,
                &laid,
                (
                    60.0 - laid.width / 2.0,
                    top_y + i as f32 * step - laid.height / 2.0,
                ),
                rgb(0x5B_3E_28),
                t,
            );
        }
    } else {
        for (y, to) in [(125.0, 74.0), (135.0, 68.0)] {
            if let Some(s) = line((44.0, y), (to, y)) {
                cv.stroke(&s, rgb(0xB9_AC_98), 1.8, t);
            }
        }
    }
    Some(())
}
