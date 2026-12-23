//! macOS 15 风格自绘下拉选择框（Pop-Up Button）底板与右侧双箭头徽章渲染。

use tiny_skia::{PathBuilder, Transform};

use crate::{canvas::Canvas, frame::Frame};

use super::{
    super::{
        Theme, UiRect, hairline,
        primitives::{draw_bottom_shade, draw_rounded_fill, draw_rounded_stroke},
        rgba_color, safe_scale, with_alpha,
    },
    ControlState, btn_fill, draw_top_highlight, pick, shadow,
};

/// 右侧双箭头徽章宽度与右侧边距（供平台层绘制文字时预留安全右边距）。
pub const DROPDOWN_CHEVRON_RESERVE: f32 = 26.0;

fn stroke_chevron(cv: &mut Canvas, cx: f32, cy: f32, half_w: f32, dy: f32, color: [u8; 4]) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - half_w, cy + dy);
    pb.line_to(cx, cy - dy);
    pb.line_to(cx + half_w, cy + dy);
    if let Some(path) = pb.finish() {
        cv.stroke(&path, rgba_color(color), 1.35, Transform::identity());
    }
}

/// 渲染单个 macOS 15 风格下拉选择框底板（含聚焦光环与右侧双箭头徽章，不含文字）。
/// `state.checked` 表示弹出列表当前处于展开状态。
pub fn render_dropdown_frame(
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

    let rect = UiRect::new(
        1.0,
        1.0,
        (pw as f32 / s - 2.0).max(2.0),
        (ph as f32 / s - 2.0).max(2.0),
    );
    let rad = theme.radius_control.min(rect.h * 0.48);
    let hl = hairline(s);
    let dark = theme.is_dark();
    let active = !state.disabled && (state.checked || state.pressed);

    if !state.disabled && (state.focused || state.checked) {
        let halo = UiRect::new(rect.x - 0.8, rect.y - 0.8, rect.w + 1.6, rect.h + 1.6);
        draw_rounded_stroke(&mut cv, halo, rad + 0.8, 1.8, theme.input_focus_ring);
    }

    if !state.disabled && !state.pressed {
        shadow(&mut cv, rect, rad, 2, 0.8, 0.5, pick(dark, 0.22, 0.08));
    }

    let fill = if state.disabled {
        theme.input_disabled_bg
    } else if state.checked {
        theme.btn_hover
    } else {
        btn_fill(theme, state, false)
    };
    draw_rounded_fill(&mut cv, rect, rad, fill);

    let border = if !state.disabled && (state.checked || state.focused) {
        with_alpha(theme.accent, pick(dark, 150, 125))
    } else {
        theme.btn_border
    };
    draw_rounded_stroke(&mut cv, rect, rad, hl, border);

    if !state.disabled && !state.pressed {
        if dark {
            draw_top_highlight(&mut cv, rect, rad, [255, 255, 255, 20]);
        }
        draw_bottom_shade(&mut cv, rect, rad, theme.btn_border_bottom);
    }

    // 右侧 macOS 15 风格紧凑圆角徽章 + 上下双箭头（⌃⌄）
    let badge_side = (rect.h - 7.0).clamp(14.0, 18.0);
    let badge_x = rect.right() - badge_side - 4.0;
    let badge_y = rect.y + (rect.h - badge_side) * 0.5;
    if badge_x > rect.x + 8.0 {
        let badge = UiRect::new(badge_x, badge_y, badge_side, badge_side);
        let badge_rad = (rad - 1.5).clamp(3.0, 4.5);
        let (badge_fill, chev_color) = if state.disabled {
            (
                with_alpha(theme.text_disabled, pick(dark, 28, 22)),
                theme.text_disabled,
            )
        } else if active || state.hovered {
            let fill = if state.pressed {
                theme.accent_pressed
            } else if state.hovered && !state.checked {
                theme.accent_hover
            } else {
                theme.accent
            };
            (fill, theme.text_on_accent)
        } else {
            (with_alpha(theme.accent, pick(dark, 46, 26)), theme.accent)
        };
        draw_rounded_fill(&mut cv, badge, badge_rad, badge_fill);

        let cx = badge.x + badge.w * 0.5;
        let cy = badge.y + badge.h * 0.5;
        let half_w = (badge.w * 0.17).clamp(2.4, 3.2);
        let dy = (badge.h * 0.085).clamp(1.2, 1.6);
        let offset = (badge.h * 0.17).clamp(2.4, 3.1);
        stroke_chevron(&mut cv, cx, cy - offset, half_w, dy, chev_color);
        stroke_chevron(&mut cv, cx, cy + offset, half_w, -dy, chev_color);
    }

    Some(cv.into_frame())
}
