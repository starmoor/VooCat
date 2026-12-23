//! macOS 15 风格弹出菜单逐像素渲染：镂空投影、磨砂背板、分隔线、胶囊选中态与文本绘制。

use crate::{
    canvas::Canvas,
    frame::Frame,
    text::{self, Font},
};

use super::super::{
    Theme, UiRect, hairline,
    primitives::{
        ShadowSpec, draw_checkmark, draw_divider_with_color, draw_outer_shadow, draw_rounded_fill,
        draw_rounded_stroke,
    },
    rgba_color, safe_scale, with_alpha,
};
use super::{
    MenuItem, MenuLayout, MenuStyle, PANEL_INSET_X, TEXT_PAD_L, TEXT_PAD_R, fit_single_line,
};

/// 弹出菜单渲染参数（收拢交互态、缩放、主题、样式、合成加粗与高斯模糊背板）。
#[derive(Debug, Clone, Copy)]
pub struct MenuRender<'a> {
    pub hovered: Option<usize>,
    pub pressed: Option<usize>,
    pub scale: f32,
    pub theme: &'a Theme,
    pub style: MenuStyle,
    /// 单文件字体无匹配字重时的克制合成加粗强度（`0.0..=1.0`，`0.0` 为关闭）。
    pub embolden: f32,
    /// 可选的已模糊桌面背板（尺寸须与 `layout.pixel_size(scale)` 一致）。
    pub backdrop: Option<&'a Frame>,
}

/// 渲染 macOS 15 弹出菜单（外扩镂空投影、纯 alpha 半透明圆角底板、内高光细边、分隔线与胶囊选中态）。
pub fn render_menu(
    items: &[MenuItem<'_>],
    layout: &MenuLayout,
    font: &Font,
    opts: MenuRender<'_>,
) -> Option<Frame> {
    let s = safe_scale(opts.scale);
    let st = opts.style.sanitized();
    let theme = opts.theme;
    let dark = theme.is_dark();
    let (pw, ph) = layout.pixel_size(s);
    let mut cv = Canvas::new_pixels(pw, ph, s)?;
    let panel = layout.panel;
    let rad = theme.radius_menu;
    let hl = hairline(s);

    // 投影挖空面板内区，避免调低 bg_alpha 做纯 alpha 半透明时底影渗入面板发灰。
    draw_outer_shadow(
        &mut cv,
        panel,
        rad,
        &[
            ShadowSpec {
                layers: 8,
                spread: 11.5,
                offset_y: 6.5,
                max_alpha: if dark { 0.44 } else { 0.24 },
            },
            ShadowSpec {
                layers: 2,
                spread: 1.5,
                offset_y: 1.0,
                max_alpha: if dark { 0.28 } else { 0.14 },
            },
        ],
    );

    if let Some(bg) = opts.backdrop
        && bg.width == pw
        && bg.height == ph
        && let Some(sz) = tiny_skia::IntSize::from_wh(pw, ph)
        && let Some(pm) = tiny_skia::Pixmap::from_vec(bg.rgba.clone(), sz)
        && let Some(clip) =
            crate::canvas::rounded_rect(panel.x, panel.y, panel.right(), panel.bottom(), rad)
    {
        cv.clipped(&clip, tiny_skia::Transform::identity(), |layer| {
            layer.paste(&pm, 0.0, 0.0);
        });
    }
    draw_rounded_fill(&mut cv, panel, rad, with_alpha(theme.menu_bg, st.bg_alpha));
    let inner = UiRect::new(
        panel.x + hl,
        panel.y + hl,
        panel.w - hl * 2.0,
        panel.h - hl * 2.0,
    );
    draw_rounded_stroke(
        &mut cv,
        inner,
        (rad - hl).max(1.0),
        hl,
        theme.menu_inner_rim,
    );
    draw_rounded_stroke(&mut cv, panel, rad, hl, theme.menu_border);

    let sep_l = panel.x + PANEL_INSET_X + 9.0;
    let sep_r = panel.right() - PANEL_INSET_X - 9.0;
    let sep_alpha = if dark {
        theme.divider[3].saturating_mul(3).clamp(72, 108)
    } else {
        theme.divider[3].saturating_mul(3).clamp(64, 96)
    };
    let sep_color = with_alpha(theme.divider, sep_alpha);
    for &sy in &layout.separator_ys {
        draw_divider_with_color(&mut cv, sep_l, sep_r, sy, sep_color);
    }

    let text_x = if layout.has_check_col {
        panel.x + PANEL_INSET_X + layout.check_col_w + 4.0
    } else {
        panel.x + PANEL_INSET_X + TEXT_PAD_L
    };
    let check_cx = panel.x + PANEL_INSET_X + layout.check_col_w * 0.55;
    let check_stroke = 1.85;

    for (idx, it) in items.iter().enumerate() {
        let Some(rect) = layout.row_rects.get(idx).copied().flatten() else {
            continue;
        };
        let is_pressed = opts.pressed == Some(idx);
        let is_hovered = opts.hovered == Some(idx);
        let active = it.enabled && (is_hovered || is_pressed);
        if active {
            let pill = if is_pressed {
                theme.accent_pressed
            } else {
                theme.accent
            };
            draw_rounded_fill(&mut cv, rect, theme.radius_menu_item, pill);
        }
        let fg = if !it.enabled {
            theme.text_disabled
        } else if active {
            theme.text_on_accent
        } else {
            theme.text_primary
        };
        if it.checked {
            draw_checkmark(
                &mut cv,
                check_cx,
                rect.y + rect.h * 0.52,
                layout.check_size,
                check_stroke,
                fg,
            );
        }
        let right_pad = if it.has_submenu {
            TEXT_PAD_R + 10.0
        } else {
            TEXT_PAD_R
        };
        let max_text_w = (rect.right() - text_x - right_pad).max(1.0);
        let tlay = fit_single_line(font, layout.font_size, it.label, max_text_w);
        let ty = rect.y + (rect.h - tlay.line_height / 1.3) * 0.5 - 1.0 + st.text_y_offset;
        text::draw_weighted(
            &mut cv,
            font,
            &tlay,
            (text_x, ty),
            rgba_color(fg),
            opts.embolden,
        );
        if it.has_submenu {
            let cx = rect.right() - 10.5;
            let cy = rect.y + rect.h * 0.5;
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(cx - 2.2, cy - 3.6);
            pb.line_to(cx + 1.6, cy);
            pb.line_to(cx - 2.2, cy + 3.6);
            if let Some(path) = pb.finish() {
                cv.stroke(&path, rgba_color(fg), 1.5, tiny_skia::Transform::identity());
            }
        }
    }

    Some(cv.into_frame())
}
