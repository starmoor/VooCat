//! macOS 15 风格自定义滑块控件（`VooCatSlider`）矢量底板渲染：圆角轨道、已选高亮填充、可选默认刻度线与悬浮圆形把手。

use crate::{canvas::Canvas, frame::Frame};

use super::super::{
    Theme, UiRect, hairline,
    primitives::{draw_rounded_fill, draw_rounded_stroke},
    rgba_color, safe_scale, with_alpha,
};
use super::{pick, shadow};

/// 控件右侧预留给百分比/数值文本的逻辑宽度（px）。
pub const SLIDER_VALUE_RESERVE: f32 = 44.0;
/// 滑块轨道左端圆心逻辑留白（确保圆形把手在 0% 处不被裁切）。
pub const SLIDER_TRACK_PAD_LEFT: f32 = 9.0;
/// 滑块轨道右端与数值标签之间的逻辑留白。
pub const SLIDER_TRACK_PAD_RIGHT: f32 = 10.0;

/// 滑块渲染状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderState {
    /// 当前值归一化比例 `0.0..=1.0`。
    pub ratio: f32,
    /// 可选默认吸附刻度归一化比例（如小猫大小的 100% 刻度）。
    pub snap_ratio: Option<f32>,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}

/// 计算滑块轨道有效水平范围 `(x0, x1)`（逻辑像素）。
pub fn slider_track_bounds(logical_w: f32) -> (f32, f32) {
    let x0 = SLIDER_TRACK_PAD_LEFT;
    let x1 = (logical_w - SLIDER_VALUE_RESERVE - SLIDER_TRACK_PAD_RIGHT).max(x0 + 12.0);
    (x0, x1)
}

/// 渲染滑块底板（不含右侧 ClearType 数值文字）。
pub fn render_slider_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    bg: [u8; 4],
    theme: &Theme,
    state: SliderState,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    cv.fill_solid(rgba_color(bg));

    let lw = pw as f32 / s;
    let lh = ph as f32 / s;
    let (x0, x1) = slider_track_bounds(lw);
    let track_w = (x1 - x0).max(1.0);
    let track_h = 4.0;
    let cy = lh * 0.5;
    let track_y = cy - track_h * 0.5;
    let hl = hairline(s);
    let dark = theme.is_dark();

    // 1. 背景轨道
    let track_color = if state.disabled {
        theme.toggle_off_disabled
    } else if state.hovered && !state.pressed {
        theme.toggle_off_hover
    } else {
        theme.toggle_off
    };
    draw_rounded_fill(
        &mut cv,
        UiRect::new(x0, track_y, track_w, track_h),
        track_h * 0.5,
        track_color,
    );

    // 2. 可选默认刻度（例如 100% 标准大小）
    if let Some(snap) = state.snap_ratio
        && snap.is_finite()
    {
        let sr = snap.clamp(0.0, 1.0);
        let sx = x0 + track_w * sr;
        let tick_color = if dark {
            with_alpha(theme.text_secondary, 150)
        } else {
            with_alpha(theme.text_secondary, 120)
        };
        draw_rounded_fill(
            &mut cv,
            UiRect::new(sx - 1.0, cy - 4.5, 2.0, 9.0),
            1.0,
            tick_color,
        );
    }

    // 3. 左侧已选高亮填充
    let ratio = if state.ratio.is_finite() {
        state.ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_cx = x0 + track_w * ratio;
    let fill_w = (thumb_cx - x0).max(0.0);
    if fill_w > 0.5 {
        let fill_color = if state.disabled {
            theme.accent_disabled
        } else if state.pressed {
            theme.accent_pressed
        } else if state.hovered {
            theme.accent_hover
        } else {
            theme.accent
        };
        draw_rounded_fill(
            &mut cv,
            UiRect::new(x0, track_y, fill_w.max(track_h), track_h),
            track_h * 0.5,
            fill_color,
        );
    }

    // 4. 圆形把手（含焦点环、柔和投影与细描边）
    let radius = if state.pressed {
        7.5
    } else if state.hovered {
        7.2
    } else {
        6.8
    };
    let knob = UiRect::new(thumb_cx - radius, cy - radius, radius * 2.0, radius * 2.0);
    if state.focused && !state.disabled {
        let halo = UiRect::new(knob.x - 1.6, knob.y - 1.6, knob.w + 3.2, knob.h + 3.2);
        draw_rounded_stroke(&mut cv, halo, radius + 1.6, 1.8, theme.input_focus_ring);
    }
    if !state.disabled {
        shadow(&mut cv, knob, radius, 2, 1.0, 0.7, pick(dark, 0.34, 0.18));
    }
    let knob_fill = if state.disabled {
        theme.btn_disabled
    } else if state.pressed {
        theme.seg_thumb_pressed
    } else {
        theme.toggle_knob
    };
    draw_rounded_fill(&mut cv, knob, radius, knob_fill);
    let border = if state.disabled {
        theme.btn_border
    } else if state.pressed || state.focused {
        with_alpha(theme.accent, pick(dark, 210, 185))
    } else {
        pick(dark, [255, 255, 255, 42], [0, 0, 0, 44])
    };
    draw_rounded_stroke(&mut cv, knob, radius, hl, border);

    Some(cv.into_frame())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{SEQUOIA, SEQUOIA_DARK};

    #[test]
    fn render_slider_frame_produces_valid_rgba_for_light_and_dark() {
        for theme in [&SEQUOIA, &SEQUOIA_DARK] {
            let state = SliderState {
                ratio: 0.4,
                snap_ratio: Some(0.4),
                hovered: true,
                pressed: false,
                focused: true,
                disabled: false,
            };
            let Some(frame) = render_slider_frame(220, 26, 1.0, theme.card_bg, theme, state) else {
                panic!("slider frame should render");
            };
            assert_eq!(frame.width, 220);
            assert_eq!(frame.height, 26);
            assert_eq!(frame.rgba.len(), 220 * 26 * 4);
        }
        let (x0, x1) = slider_track_bounds(220.0);
        assert!(x1 > x0 + 100.0);
    }
}
