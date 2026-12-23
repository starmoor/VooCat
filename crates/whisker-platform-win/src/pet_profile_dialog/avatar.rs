//! 「我的猫咪」顶部档案卡实时品种头像合成渲染。

use whisker_core::{pose::Pose, stats::Breed};
use whisker_render::{
    canvas::Canvas,
    cat::{CANVAS, Look, render as render_cat},
    frame::Frame,
    ui::{
        Theme, UiRect,
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
};

use crate::ui::widgets::composite_premul_over;

use super::layout::R_AVATAR;

/// 在顶部档案卡左侧徽章区合成实时程序化品种小猫头像。
pub(super) fn overlay_cat_avatar(frame: &mut Frame, scale: f32, t: &Theme, breed: Breed) {
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    let badge = UiRect::new(
        R_AVATAR.x as f32,
        R_AVATAR.y as f32,
        R_AVATAR.w as f32,
        R_AVATAR.h as f32,
    );
    let fill = if t.is_dark() {
        [255, 255, 255, 18]
    } else {
        [217, 146, 69, 24]
    };
    draw_rounded_fill(&mut cv, badge, 14.0, fill);
    draw_rounded_stroke(&mut cv, badge, 14.0, 1.0, t.card_border);
    let badge_layer = cv.into_frame();
    composite_premul_over(frame, &badge_layer);

    let cat_scale = (R_AVATAR.w as f32 / CANVAS as f32) * 1.18 * scale;
    let Some(cat) = render_cat(&Pose::default(), &Look::from_breed(breed), cat_scale) else {
        return;
    };
    let bx0 = (R_AVATAR.x as f32 * scale).round() as i32 + 2;
    let by0 = (R_AVATAR.y as f32 * scale).round() as i32 + 2;
    let bw = (R_AVATAR.w as f32 * scale).round() as i32 - 4;
    let bh = (R_AVATAR.h as f32 * scale).round() as i32 - 4;
    let ox = bx0 + (bw - cat.width as i32) / 2;
    let oy = by0 + (bh - cat.height as i32) / 2 + (3.0 * scale).round() as i32;
    let fw = frame.width as i32;
    let fh = frame.height as i32;
    for sy in 0..cat.height as i32 {
        let dy = oy + sy;
        if dy < by0 || dy >= by0 + bh || dy < 0 || dy >= fh {
            continue;
        }
        for sx in 0..cat.width as i32 {
            let dx = ox + sx;
            if dx < bx0 || dx >= bx0 + bw || dx < 0 || dx >= fw {
                continue;
            }
            let sp = (sy as usize * cat.width as usize + sx as usize) * 4;
            let sa = cat.rgba[sp + 3];
            if sa == 0 {
                continue;
            }
            let dp = (dy as usize * frame.width as usize + dx as usize) * 4;
            let inv = 1.0 - (sa as f32 / 255.0);
            for c in 0..3 {
                let blended = cat.rgba[sp + c] as f32 + frame.rgba[dp + c] as f32 * inv;
                frame.rgba[dp + c] = blended.round().clamp(0.0, 255.0) as u8;
            }
            let out_a = sa as f32 + frame.rgba[dp + 3] as f32 * inv;
            frame.rgba[dp + 3] = out_a.round().clamp(0.0, 255.0) as u8;
        }
    }
}
