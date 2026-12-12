//! macOS 15 风格分段控件底板渲染：凹槽轨道、悬浮选中胶囊与细竖分隔线。

use tiny_skia::{PathBuilder, Transform};

use crate::{canvas::Canvas, frame::Frame};

use super::super::{
    Theme, UiRect, hairline,
    primitives::{draw_rounded_fill, draw_rounded_stroke},
    rgba_color, safe_scale,
};
use super::{SegmentedState, draw_top_highlight, pick, shadow};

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
