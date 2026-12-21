//! 面板与磨砂浮窗底板渲染：窗口分组卡片背景、模糊背板合成与现代输入浮窗底板。

use crate::{canvas::Canvas, frame::Frame};

use crate::ui::{
    InputSpec, PanelSurface, Theme, UiRect, hairline,
    primitives::{
        draw_card, draw_divider, draw_input_frame, draw_rounded_fill, draw_rounded_stroke,
    },
    rgba_color, safe_scale, with_alpha,
};

use super::pick;

/// 第四幕 80% 半透明磨砂表层色与输入框纯色底（供平台层 `WM_CTLCOLOREDIT` 字节级对齐）。
pub const CALL_FROST_LIGHT: [u8; 4] = [252, 250, 248, 204];
pub const CALL_FROST_DARK: [u8; 4] = [34, 35, 40, 204];
pub const CALL_INPUT_LIGHT: [u8; 4] = [255, 255, 255, 255];
pub const CALL_INPUT_DARK: [u8; 4] = [37, 38, 43, 255];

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

/// 渲染 Win11 DWM Acrylic 面板底板：窗口留白保持全透明（alpha = 0）以透出系统实时毛玻璃，
/// 卡片、分隔线与输入框保持不透明清晰层次。
pub fn render_panel_bg_acrylic(
    pw: u32,
    ph: u32,
    scale: f32,
    theme: &Theme,
    surface: &PanelSurface<'_>,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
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

fn draw_call_inputs(
    cv: &mut Canvas,
    scale: f32,
    theme: &Theme,
    inputs: &[InputSpec],
    input_radius: f32,
) {
    let (dark, hl) = (theme.is_dark(), hairline(scale));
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
            draw_rounded_stroke(cv, halo, input_radius + 1.3, 2.5, glow);
        }
        draw_rounded_fill(cv, r, input_radius, in_fill);
        let (bw, bc) = if active {
            (1.2, theme.accent)
        } else {
            (hl, in_rim)
        };
        draw_rounded_stroke(cv, r, input_radius, bw, bc);
    }
}

/// 渲染 80% 半透明高斯模糊真圆角现代输入浮窗底板（供「呼叫喵星」与快捷聊天栏复用）。
#[allow(clippy::too_many_arguments)]
pub fn render_frosted_call_bg(
    pw: u32,
    ph: u32,
    scale: f32,
    theme: &Theme,
    inputs: &[InputSpec],
    corner_radius: f32,
    input_radius: f32,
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
    draw_call_inputs(&mut cv, s, theme, inputs, input_radius);
    Some(cv.into_frame())
}

/// 渲染 Win11 DWM Acrylic 输入浮窗底板：背景全透明（alpha = 0）让系统原生实时毛玻璃、圆角与阴影透出，
/// 仅绘制不透明圆角输入框填充、聚焦光晕与描边。
pub fn render_acrylic_call_bg(
    pw: u32,
    ph: u32,
    scale: f32,
    theme: &Theme,
    inputs: &[InputSpec],
    input_radius: f32,
) -> Option<Frame> {
    let s = safe_scale(scale);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    draw_call_inputs(&mut cv, s, theme, inputs, input_radius);
    Some(cv.into_frame())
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
        for (t, exp) in [
            (&SEQUOIA, CALL_INPUT_LIGHT),
            (&SEQUOIA_DARK, CALL_INPUT_DARK),
        ] {
            let f =
                render_frosted_call_bg(384, 192, 1.0, t, &ins, 14.0, 10.0, Some(&back)).unwrap();
            assert_ne!(&f.rgba[(50 * 384 + 360) * 4..][..3], &t.window_bg[..3]);
            assert_eq!(&f.rgba[(99 * 384 + 192) * 4..][..4], &exp);
        }
    }

    #[test]
    fn acrylic_call_leaves_background_transparent_and_fills_input() {
        let ins = [InputSpec::new(20.0, 82.0, 344.0, 34.0, true, true)];
        for (t, exp) in [
            (&SEQUOIA, CALL_INPUT_LIGHT),
            (&SEQUOIA_DARK, CALL_INPUT_DARK),
        ] {
            let f = render_acrylic_call_bg(384, 192, 1.0, t, &ins, 10.0).unwrap();
            assert_eq!(f.rgba[(10 * 384 + 10) * 4 + 3], 0);
            assert_eq!(&f.rgba[(99 * 384 + 192) * 4..][..4], &exp);
        }
    }
}
