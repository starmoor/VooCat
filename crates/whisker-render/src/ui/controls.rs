//! macOS 15 风格控件外观渲染：按钮、开关、紧凑复选框、分段控件、面板背景与 Sheet 对话框底板。
//! 所有控件均按精确物理像素输出预乘 RGBA，文字可由平台层 ClearType 叠加或直接自绘。
//!
//! 子模块导航：下拉选择框底板渲染 `dropdown`、面板与磨砂浮窗底板渲染 `panel`、分段控件底板渲染 `segmented`、滑块底板渲染 `slider`、开关与复选框底板渲染 `toggles`。

mod dropdown;
mod panel;
mod segmented;
mod slider;
mod toggles;

pub use dropdown::{DROPDOWN_CHEVRON_RESERVE, render_dropdown_frame};
pub use panel::{
    CALL_FROST_DARK, CALL_FROST_LIGHT, CALL_INPUT_DARK, CALL_INPUT_LIGHT, render_acrylic_call_bg,
    render_frosted_call_bg, render_panel_bg, render_panel_bg_acrylic,
    render_panel_bg_with_backdrop,
};
pub use segmented::render_segmented_frame;
pub use slider::{
    SLIDER_TRACK_PAD_LEFT, SLIDER_TRACK_PAD_RIGHT, SLIDER_VALUE_RESERVE, SliderState,
    render_slider_frame, slider_track_bounds,
};
pub use toggles::{render_checkbox_frame, render_toggle_frame};

use tiny_skia::{PathBuilder, Transform};

use crate::{canvas::Canvas, frame::Frame};

use super::{
    Theme, UiRect, hairline,
    primitives::{
        ShadowSpec, draw_bottom_shade, draw_rounded_fill, draw_rounded_stroke, draw_soft_shadow,
    },
    rgba_color, safe_scale, with_alpha,
};

/// 按钮语义级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Subtle,
    Destructive,
}

/// 控件交互状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ControlState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
    pub checked: bool,
}

/// 开关轨道在控件矩形内的停靠方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleAlign {
    Left,
    Right,
}

/// 分段控件渲染状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentedState {
    pub count: usize,
    pub selected: usize,
    pub hovered: Option<usize>,
    pub pressed: Option<usize>,
    pub focused: bool,
    pub disabled: bool,
}

/// macOS 15 开关轨道默认逻辑尺寸。
pub const TOGGLE_W: f32 = 34.0;
pub const TOGGLE_H: f32 = 19.0;
/// 紧凑复选框默认逻辑边长（适配调试窗口高密度行高）。
pub const CHECKBOX_SIZE: f32 = 15.0;

/// 返回按钮对应的推荐文字颜色（RGBA）。
pub const fn button_text_color(theme: &Theme, kind: ButtonKind, state: ControlState) -> [u8; 4] {
    if state.disabled {
        return match kind {
            ButtonKind::Primary => {
                with_alpha(theme.text_on_accent, pick(theme.is_dark(), 185, 225))
            }
            _ => theme.text_disabled,
        };
    }
    match kind {
        ButtonKind::Primary => theme.text_on_accent,
        ButtonKind::Secondary => theme.text_primary,
        ButtonKind::Subtle => theme.accent,
        ButtonKind::Destructive => theme.destructive,
    }
}

pub(super) const fn pick<T: Copy>(dark: bool, d: T, l: T) -> T {
    if dark { d } else { l }
}

pub(super) const fn accent_fill(t: &Theme, s: ControlState) -> [u8; 4] {
    if s.disabled {
        t.accent_disabled
    } else if s.pressed {
        t.accent_pressed
    } else if s.hovered {
        t.accent_hover
    } else {
        t.accent
    }
}

pub(super) const fn btn_fill(t: &Theme, s: ControlState, dest: bool) -> [u8; 4] {
    if s.disabled {
        t.btn_disabled
    } else if s.pressed {
        if dest {
            t.destructive_bg_pressed
        } else {
            t.btn_pressed
        }
    } else if s.hovered {
        if dest {
            t.destructive_bg_hover
        } else {
            t.btn_hover
        }
    } else {
        t.btn_bg
    }
}

pub(super) fn shadow(
    cv: &mut Canvas,
    r: UiRect,
    rad: f32,
    layers: u32,
    spread: f32,
    oy: f32,
    alpha: f32,
) {
    let spec = ShadowSpec {
        layers,
        spread,
        offset_y: oy,
        max_alpha: alpha,
    };
    draw_soft_shadow(cv, r, rad, spec);
}

/// 渲染单个按钮底板（不含文字）。
pub fn render_button_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    bg: [u8; 4],
    theme: &Theme,
    kind: ButtonKind,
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
    let (rad, hl, dark) = (
        theme.radius_control.min(rect.h * 0.48),
        hairline(s),
        theme.is_dark(),
    );
    if state.focused && !state.disabled {
        let halo = UiRect::new(rect.x - 0.8, rect.y - 0.8, rect.w + 1.6, rect.h + 1.6);
        draw_rounded_stroke(&mut cv, halo, rad + 0.8, 1.8, theme.input_focus_ring);
    }
    match kind {
        ButtonKind::Primary => {
            if !state.disabled && !state.pressed {
                shadow(&mut cv, rect, rad, 2, 1.0, 0.7, pick(dark, 0.28, 0.14));
            }
            draw_rounded_fill(&mut cv, rect, rad, accent_fill(theme, state));
            if !state.disabled {
                let border = pick(dark, [255, 255, 255, 24], [0, 0, 0, 26]);
                draw_rounded_stroke(&mut cv, rect, rad, hl, border);
                draw_top_highlight(&mut cv, rect, rad, [255, 255, 255, pick(dark, 42, 58)]);
            }
        }
        ButtonKind::Secondary | ButtonKind::Destructive => {
            let dest = matches!(kind, ButtonKind::Destructive);
            if !state.disabled && !state.pressed {
                shadow(&mut cv, rect, rad, 2, 0.8, 0.5, pick(dark, 0.22, 0.08));
            }
            draw_rounded_fill(&mut cv, rect, rad, btn_fill(theme, state, dest));
            let border = if dest && !state.disabled && (state.hovered || state.pressed) {
                theme.destructive_border
            } else {
                theme.btn_border
            };
            draw_rounded_stroke(&mut cv, rect, rad, hl, border);
            if !state.disabled && !state.pressed {
                if !dest && dark {
                    draw_top_highlight(&mut cv, rect, rad, [255, 255, 255, 20]);
                }
                draw_bottom_shade(&mut cv, rect, rad, theme.btn_border_bottom);
            }
        }
        ButtonKind::Subtle => {
            let alpha = if state.disabled {
                0
            } else if state.pressed {
                pick(dark, 52, 34)
            } else if state.hovered {
                pick(dark, 28, 18)
            } else {
                0
            };
            if alpha > 0 {
                draw_rounded_fill(&mut cv, rect, rad, with_alpha(theme.accent, alpha));
            }
        }
    }
    Some(cv.into_frame())
}

pub(super) fn draw_top_highlight(cv: &mut Canvas, rect: UiRect, radius: f32, color: [u8; 4]) {
    let ok = rect.x.is_finite() && rect.y.is_finite() && rect.w.is_finite() && rect.h.is_finite();
    if !ok || rect.w < 3.0 || rect.h <= 0.0 {
        return;
    }
    let r = if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    };
    let hl = hairline(cv.scale());
    let inset = r.min(rect.w * 0.25).max(1.5);
    let y = rect.y + hl * 1.1;
    let mut pb = PathBuilder::new();
    pb.move_to(rect.x + inset, y);
    pb.line_to(rect.right() - inset, y);
    if let Some(path) = pb.finish() {
        cv.stroke(&path, rgba_color(color), hl, Transform::identity());
    }
}
