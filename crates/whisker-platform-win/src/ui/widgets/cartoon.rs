//! 手绘卡通贴纸按钮离屏渲染：透明画布绘制后按 alpha 阈值硬切换色键，杜绝品红抗锯齿紫边。

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{
        UiRect,
        controls::ControlState,
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
};

pub(super) const CARTOON_INK: [u8; 4] = [74, 44, 29, 255];

/// 渲染第三幕鱼形铭牌手绘卡通贴纸按钮：透明画布绘制后按 alpha 阈值硬切换色键，杜绝品红抗锯齿紫边。
pub(super) fn render_cartoon_button_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    color_key: [u8; 4],
    primary: bool,
    state: ControlState,
) -> Option<Frame> {
    let s = if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.25, 16.0)
    } else {
        1.0
    };
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    let (w, h) = (pw as f32 / s, ph as f32 / s);
    let lip = 2.0;
    let press_dy = if state.pressed && !state.disabled {
        1.5
    } else {
        0.0
    };
    let body = UiRect::new(
        1.5,
        1.5 + press_dy,
        (w - 3.0).max(6.0),
        (h - 3.0 - lip).max(8.0),
    );
    let rad = (body.h * 0.44).min(11.0);
    let shadow = UiRect::new(body.x, body.y + (lip - press_dy).max(0.5), body.w, body.h);
    draw_rounded_fill(&mut cv, shadow, rad, CARTOON_INK);
    draw_rounded_stroke(&mut cv, shadow, rad, 2.0, CARTOON_INK);

    let fill = match (primary, state.disabled, state.pressed, state.hovered) {
        (true, true, _, _) => [226, 198, 146, 255],
        (true, false, true, _) => [231, 166, 51, 255],
        (true, false, false, true) => [255, 198, 92, 255],
        (true, false, false, false) => [246, 185, 72, 255],
        (false, true, _, _) => [236, 228, 212, 255],
        (false, false, true, _) => [245, 225, 184, 255],
        (false, false, false, true) => [255, 239, 206, 255],
        (false, false, false, false) => [255, 246, 226, 255],
    };
    draw_rounded_fill(&mut cv, body, rad, fill);
    let hi_inset = (rad * 0.55).max(5.0);
    if !state.disabled && body.w > hi_inset * 2.0 + 4.0 {
        let hi = UiRect::new(
            body.x + hi_inset,
            body.y + 2.4,
            body.w - hi_inset * 2.0,
            2.0,
        );
        let hi_col = if primary {
            [255, 252, 240, 165]
        } else {
            [255, 255, 255, 190]
        };
        draw_rounded_fill(&mut cv, hi, 1.0, hi_col);
    }
    draw_rounded_stroke(&mut cv, body, rad, 2.0, CARTOON_INK);

    let mut frame = cv.into_frame();
    for px in frame.rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a < 128 {
            px.copy_from_slice(&color_key);
        } else if a < 255 {
            let inv = (255 - a) as u16;
            for c in 0..3 {
                px[c] = (px[c] as u16 + (CARTOON_INK[c] as u16 * inv) / 255).min(255) as u8;
            }
            px[3] = 255;
        }
    }
    Some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cartoon_button_corners_are_exact_colorkey_and_opaque_center() {
        let key = [255, 0, 255, 255];
        for primary in [false, true] {
            let f = render_cartoon_button_frame(84, 28, 1.0, key, primary, ControlState::default())
                .expect("cartoon frame");
            assert_eq!(&f.rgba[0..4], &key);
            assert_eq!(&f.rgba[(83 * 4)..(84 * 4)], &key);
            let center = (14 * 84 + 42) * 4;
            assert_eq!(f.rgba[center + 3], 255);
            assert_ne!(&f.rgba[center..center + 4], &key);
        }
    }
}
