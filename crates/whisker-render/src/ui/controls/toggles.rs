//! macOS 15 风格开关与紧凑复选框控件底板渲染。

use crate::{canvas::Canvas, frame::Frame};

use super::{
    CHECKBOX_SIZE, ControlState, TOGGLE_H, TOGGLE_W, ToggleAlign, accent_fill, btn_fill, pick,
    shadow,
};
use crate::ui::{
    Theme, UiRect, hairline,
    primitives::{draw_checkmark, draw_rounded_fill, draw_rounded_stroke},
    rgba_color, safe_scale,
};

/// 渲染 macOS 15 胶囊开关底板（标签文字由平台层按 `align` 留白绘制）。
pub fn render_toggle_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    bg: [u8; 4],
    theme: &Theme,
    align: ToggleAlign,
    state: ControlState,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    cv.fill_solid(rgba_color(bg));
    let (w, h) = (pw as f32 / s, ph as f32 / s);
    let (tw, th) = (
        TOGGLE_W.min((w - 2.0).max(20.0)),
        TOGGLE_H.min((h - 2.0).max(14.0)),
    );
    let tx = match align {
        ToggleAlign::Left => 1.0,
        ToggleAlign::Right => (w - tw - 1.5).max(1.0),
    };
    let (ty, rad, hl, dark) = ((h - th) * 0.5, th * 0.5, hairline(s), theme.is_dark());
    let track = UiRect::new(tx, ty, tw, th);
    if state.focused && !state.disabled {
        let halo = UiRect::new(tx - 1.0, ty - 1.0, tw + 2.0, th + 2.0);
        draw_rounded_stroke(&mut cv, halo, rad + 1.0, 1.8, theme.input_focus_ring);
    }
    let track_color = if state.checked {
        accent_fill(theme, state)
    } else if state.disabled {
        theme.toggle_off_disabled
    } else if state.pressed || state.hovered {
        theme.toggle_off_hover
    } else {
        theme.toggle_off
    };
    draw_rounded_fill(&mut cv, track, rad, track_color);
    draw_rounded_stroke(
        &mut cv,
        track,
        rad,
        hl,
        pick(dark, [255, 255, 255, 22], [0, 0, 0, 22]),
    );

    let pad = 2.0;
    let knob_d = (th - pad * 2.0).max(8.0);
    let knob_w = (knob_d
        + if state.pressed && !state.disabled {
            2.0
        } else {
            0.0
        })
    .min(tw - pad * 2.0);
    let kx = if state.checked {
        tx + tw - pad - knob_w
    } else {
        tx + pad
    };
    let knob = UiRect::new(kx, ty + (th - knob_d) * 0.5, knob_w, knob_d);
    shadow(
        &mut cv,
        knob,
        knob_d * 0.5,
        2,
        1.0,
        0.7,
        pick(dark, 0.34, 0.22),
    );
    draw_rounded_fill(&mut cv, knob, knob_d * 0.5, theme.toggle_knob);
    Some(cv.into_frame())
}

/// 渲染 macOS 15 紧凑圆角复选框底板（复选框位于左侧，右侧留给标签文字）。
pub fn render_checkbox_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    bg: [u8; 4],
    theme: &Theme,
    state: ControlState,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    cv.fill_solid(rgba_color(bg));
    let h = ph as f32 / s;
    let side = CHECKBOX_SIZE.min((h - 2.0).max(11.0));
    let (bx, by) = (1.0, (h - side) * 0.5);
    let box_rect = UiRect::new(bx, by, side, side);
    let (rad, hl) = (theme.radius_checkbox.min(side * 0.35), hairline(s));
    if state.focused && !state.disabled {
        let halo = UiRect::new(bx - 0.9, by - 0.9, side + 1.8, side + 1.8);
        draw_rounded_stroke(&mut cv, halo, rad + 0.9, 1.6, theme.input_focus_ring);
    }
    if state.checked {
        draw_rounded_fill(&mut cv, box_rect, rad, accent_fill(theme, state));
        let rim = pick(theme.is_dark(), [255, 255, 255, 24], [0, 0, 0, 22]);
        draw_rounded_stroke(&mut cv, box_rect, rad, hl, rim);
        draw_checkmark(
            &mut cv,
            bx + side * 0.5,
            by + side * 0.52,
            side * 0.56,
            1.8,
            theme.text_on_accent,
        );
    } else {
        draw_rounded_fill(&mut cv, box_rect, rad, btn_fill(theme, state, false));
        draw_rounded_stroke(&mut cv, box_rect, rad, hl, theme.btn_border);
    }
    Some(cv.into_frame())
}
