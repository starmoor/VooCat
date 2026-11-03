//! macOS 15 风格控件外观渲染：按钮、开关、紧凑复选框、分段控件、面板背景与 Sheet 对话框底板。
//! 所有控件均按精确物理像素输出预乘 RGBA，文字可由平台层 ClearType 叠加或直接自绘。

use tiny_skia::{PathBuilder, Transform};

use crate::{canvas::Canvas, frame::Frame};

use super::{
    InputSpec, PanelSurface, Theme, UiRect, hairline,
    primitives::{
        ShadowSpec, draw_bottom_shade, draw_card, draw_checkmark, draw_divider, draw_input_frame,
        draw_rounded_fill, draw_rounded_stroke, draw_soft_shadow,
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

const fn pick<T: Copy>(dark: bool, d: T, l: T) -> T {
    if dark { d } else { l }
}

const fn accent_fill(t: &Theme, s: ControlState) -> [u8; 4] {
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

const fn btn_fill(t: &Theme, s: ControlState, dest: bool) -> [u8; 4] {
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

fn shadow(cv: &mut Canvas, r: UiRect, rad: f32, layers: u32, spread: f32, oy: f32, alpha: f32) {
    let spec = ShadowSpec {
        layers,
        spread,
        offset_y: oy,
        max_alpha: alpha,
    };
    draw_soft_shadow(cv, r, rad, spec);
}

fn fill_bg(
    cv: &mut Canvas,
    pw: u32,
    ph: u32,
    s: f32,
    bg: [u8; 4],
    alpha: u8,
    back: Option<&Frame>,
) {
    if let Some(b) = back
        && b.width == pw
        && b.height == ph
        && let Some(sz) = tiny_skia::IntSize::from_wh(pw, ph)
        && let Some(pm) = tiny_skia::Pixmap::from_vec(b.rgba.clone(), sz)
    {
        cv.paste(&pm, 0.0, 0.0);
        let full = UiRect::new(0.0, 0.0, pw as f32 / s, ph as f32 / s);
        draw_rounded_fill(cv, full, 0.0, with_alpha(bg, alpha));
    } else {
        cv.fill_solid(rgba_color(bg));
    }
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

/// 渲染 macOS 15 分段控件底板（凹槽轨道 + 悬浮选中胶囊 + 细竖分隔线）。
pub fn render_segmented_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    bg: [u8; 4],
    theme: &Theme,
    state: SegmentedState,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    cv.fill_solid(rgba_color(bg));
    let count = state.count.max(1);
    let outer = UiRect::new(
        0.5,
        0.5,
        (pw as f32 / s - 1.0).max(4.0),
        (ph as f32 / s - 1.0).max(4.0),
    );
    let (rad, hl, dark) = (
        theme.radius_control.min(outer.h * 0.45),
        hairline(s),
        theme.is_dark(),
    );
    draw_rounded_fill(&mut cv, outer, rad, theme.seg_track);
    draw_rounded_stroke(
        &mut cv,
        outer,
        rad,
        hl,
        pick(dark, [255, 255, 255, 16], [0, 0, 0, 14]),
    );
    if state.focused && !state.disabled {
        draw_rounded_stroke(&mut cv, outer, rad, 1.5, theme.input_focus_ring);
    }

    let pad = 2.0;
    let (inner_w, inner_h) = (
        (outer.w - pad * 2.0).max(1.0),
        (outer.h - pad * 2.0).max(2.0),
    );
    let (seg_w, sel) = (inner_w / count as f32, state.selected.min(count - 1));
    for i in 1..count {
        if i == sel || i == sel + 1 {
            continue;
        }
        let x = outer.x + pad + seg_w * i as f32;
        let mut pb = PathBuilder::new();
        pb.move_to(x, outer.y + pad + 3.5);
        pb.line_to(x, outer.bottom() - pad - 3.5);
        if let Some(path) = pb.finish() {
            cv.stroke(&path, rgba_color(theme.seg_sep), hl, Transform::identity());
        }
    }
    if !state.disabled
        && let Some(hov) = state.hovered
        && hov < count
        && hov != sel
    {
        let hr = UiRect::new(
            outer.x + pad + seg_w * hov as f32,
            outer.y + pad,
            seg_w,
            inner_h,
        );
        draw_rounded_fill(&mut cv, hr, (rad - 1.5).max(2.0), theme.seg_hover);
    }
    let thumb = UiRect::new(
        outer.x + pad + seg_w * sel as f32,
        outer.y + pad,
        seg_w,
        inner_h,
    );
    let thumb_r = (rad - 1.2).max(2.0);
    if !state.disabled {
        shadow(&mut cv, thumb, thumb_r, 2, 1.0, 0.7, pick(dark, 0.28, 0.14));
    }
    let thumb_fill = if state.pressed == Some(sel) && !state.disabled {
        theme.seg_thumb_pressed
    } else if state.disabled {
        theme.seg_thumb_disabled
    } else {
        theme.seg_thumb
    };
    draw_rounded_fill(&mut cv, thumb, thumb_r, thumb_fill);
    draw_rounded_stroke(
        &mut cv,
        thumb,
        thumb_r,
        hl,
        pick(dark, [255, 255, 255, 28], [0, 0, 0, 20]),
    );
    if dark && !state.disabled {
        draw_top_highlight(&mut cv, thumb, thumb_r, [255, 255, 255, 22]);
    }
    Some(cv.into_frame())
}

/// 渲染整张窗口/面板底板（背景底色 + 分组内嵌卡片 + 细分隔线 + 输入框圆角描边）。
pub fn render_panel_bg(
    pw: u32,
    ph: u32,
    scale: f32,
    theme: &Theme,
    surface: &PanelSurface<'_>,
) -> Option<Frame> {
    render_panel_bg_with_backdrop(pw, ph, scale, theme, surface, None)
}

/// 渲染带可选高斯模糊背板的面板底板：有背板时以菜单同款磨砂不透明度叠底，否则填充纯色底板。
pub fn render_panel_bg_with_backdrop(
    pw: u32,
    ph: u32,
    scale: f32,
    theme: &Theme,
    surface: &PanelSurface<'_>,
    backdrop: Option<&Frame>,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    fill_bg(&mut cv, pw, ph, s, surface.bg, theme.menu_bg[3], backdrop);
    for card in surface.cards {
        draw_card(&mut cv, card.rect, card.radius, theme);
    }
    for div in surface.dividers {
        draw_divider(&mut cv, div.x0, div.x1, div.y, theme);
    }
    for input in surface.inputs {
        draw_input_frame(&mut cv, *input, theme);
    }
    Some(cv.into_frame())
}

/// 第四幕 80% 半透明磨砂表层色与输入框纯色底（供平台层 `WM_CTLCOLOREDIT` 字节级对齐）。
pub const CALL_FROST_LIGHT: [u8; 4] = [252, 250, 248, 204];
pub const CALL_FROST_DARK: [u8; 4] = [34, 35, 40, 204];
pub const CALL_INPUT_LIGHT: [u8; 4] = [255, 255, 255, 255];
pub const CALL_INPUT_DARK: [u8; 4] = [37, 38, 43, 255];

/// 渲染第四幕 80% 半透明高斯模糊真圆角现代输入浮窗底板（紧凑单栏，无「关于」大图标）。
#[allow(clippy::too_many_arguments)]
pub fn render_frosted_call_bg(
    pw: u32,
    ph: u32,
    scale: f32,
    theme: &Theme,
    inputs: &[InputSpec],
    corner_radius: f32,
    input_radius: f32,
    spark_rect: UiRect,
    backdrop: Option<&Frame>,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    let (dark, w, h, hl) = (theme.is_dark(), pw as f32 / s, ph as f32 / s, hairline(s));
    let frost = pick(dark, CALL_FROST_DARK, CALL_FROST_LIGHT);
    fill_bg(&mut cv, pw, ph, s, frost, frost[3], backdrop);
    let outer = UiRect::new(0.5, 0.5, (w - 1.0).max(2.0), (h - 1.0).max(2.0));
    let rim = pick(dark, [255, 255, 255, 40], [255, 255, 255, 190]);
    draw_rounded_stroke(&mut cv, outer, corner_radius, hl, rim);
    let edge = pick(dark, [0, 0, 0, 72], [0, 0, 0, 26]);
    draw_rounded_stroke(&mut cv, outer, corner_radius, hl, edge);
    draw_call_spark(&mut cv, spark_rect, dark);
    let in_fill = pick(dark, CALL_INPUT_DARK, CALL_INPUT_LIGHT);
    let in_rim = pick(dark, [255, 255, 255, 34], [0, 0, 0, 36]);
    for input in inputs {
        let r = input.rect;
        if r.w <= 4.0 || r.h <= 4.0 {
            continue;
        }
        let active = input.focused && input.enabled;
        if active {
            let halo = UiRect::new(r.x - 1.3, r.y - 1.3, r.w + 2.6, r.h + 2.6);
            let glow = pick(dark, [10, 132, 255, 118], [0, 122, 255, 96]);
            draw_rounded_stroke(&mut cv, halo, input_radius + 1.3, 2.5, glow);
        }
        draw_rounded_fill(&mut cv, r, input_radius, in_fill);
        let (bw, bc) = if active {
            (1.2, theme.accent)
        } else {
            (hl, in_rim)
        };
        draw_rounded_stroke(&mut cv, r, input_radius, bw, bc);
    }
    Some(cv.into_frame())
}

fn draw_call_spark(cv: &mut Canvas, r: UiRect, dark: bool) {
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    if w < 8.0 || h < 8.0 {
        return;
    }
    let d = w * 0.62;
    let dot = UiRect::new(x + 1.0, y + 2.0, d, h * 0.62);
    let amber = pick(dark, [242, 180, 76, 235], [246, 178, 66, 240]);
    draw_rounded_fill(cv, dot, d * 0.5, amber);
    let core = UiRect::new(
        dot.x + d * 0.28,
        dot.y + dot.h * 0.28,
        d * 0.44,
        dot.h * 0.44,
    );
    draw_rounded_fill(cv, core, core.w * 0.5, [255, 252, 245, 230]);
    let mut pb = PathBuilder::new();
    pb.move_to(x + d, y + h * 0.12);
    pb.quad_to(x + w * 0.92, y + h * 0.16, x + w * 0.94, y + h * 0.48);
    if let Some(p) = pb.finish() {
        cv.stroke(&p, rgba_color(amber), 1.6, Transform::identity());
    }
}

fn draw_top_highlight(cv: &mut Canvas, rect: UiRect, radius: f32, color: [u8; 4]) {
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

#[cfg(test)]
mod frosted_call_tests {
    use super::*;
    use crate::ui::{SEQUOIA, SEQUOIA_DARK};

    #[test]
    fn frosted_call_blends_backdrop_at_80_percent_and_matches_input_fill() {
        let mut back = Frame::empty(384, 192);
        back.rgba
            .chunks_exact_mut(4)
            .for_each(|p| p.copy_from_slice(&[0, 180, 255, 255]));
        let ins = [InputSpec::new(20.0, 82.0, 344.0, 34.0, true, true)];
        let sp = UiRect::new(20.0, 17.0, 14.0, 14.0);
        for (t, exp) in [
            (&SEQUOIA, CALL_INPUT_LIGHT),
            (&SEQUOIA_DARK, CALL_INPUT_DARK),
        ] {
            let f = render_frosted_call_bg(384, 192, 1.0, t, &ins, 14.0, 10.0, sp, Some(&back))
                .unwrap();
            assert_ne!(&f.rgba[(50 * 384 + 360) * 4..][..3], &t.window_bg[..3]);
            assert_eq!(&f.rgba[(99 * 384 + 192) * 4..][..4], &exp);
        }
    }
}
