//! 文字栅格化绘制：常规与合成加粗文本绘制、变换绘制及逐字形覆盖率采样。

use ab_glyph::{Font as _, PxScale, ScaleFont};
use tiny_skia::{Color, Pixmap, Transform};

use crate::canvas::Canvas;

use super::{Font, Layout, MAX_FONT_SIZE, MAX_GLYPH_DIM, MAX_GLYPH_PIXELS};

/// 把排好的字画到画布上。`origin` 是版面左上角的逻辑坐标。
pub fn draw(cv: &mut Canvas, font: &Font, layout: &Layout, origin: (f32, f32), color: Color) {
    draw_weighted(cv, font, layout, origin, color, 0.0);
}

/// 按克制水平扩笔强度绘制文字（`embolden` 在 `0.0..=1.0`，为 `0.0` 时与 `draw` 像素一致）。
pub fn draw_weighted(
    cv: &mut Canvas,
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    color: Color,
    embolden: f32,
) {
    if !origin.0.is_finite() || !origin.1.is_finite() {
        return;
    }
    let s = if embolden.is_finite() && embolden > 0.01 {
        embolden.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut buf = Vec::new();
    for_each_glyph(font, layout, origin, cv.scale(), |px, py, w, h, cov| {
        let Some(ow) = (s > 0.0).then(|| w.checked_add(1)).flatten() else {
            return cv.paint_coverage(px, py, w, h, cov, color);
        };
        let Some(len) = (ow as usize).checked_mul(h as usize) else {
            return;
        };
        buf.clear();
        buf.resize(len, 0.0);
        for (src, dst) in cov
            .chunks_exact(w as usize)
            .zip(buf.chunks_exact_mut(ow as usize))
        {
            let mut prev = 0.0f32;
            for (x, slot) in dst.iter_mut().enumerate() {
                let cur = src.get(x).copied().unwrap_or(0.0);
                *slot = (cur + prev * s * (1.0 - cur)).min(1.0);
                prev = cur;
            }
        }
        cv.paint_coverage(px, py, ow, h, &buf, color);
    });
}

/// 与 `draw` 一样，但字再经过逻辑坐标系的变换 `t`，跟着道具转、压扁、挪动。
/// `t` 作用在字已经按 `origin` 落位之后。
pub fn draw_t(
    cv: &mut Canvas,
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    color: Color,
    t: Transform,
) {
    let scale = cv.scale();
    // 字形是按像素栅格化的。同一个几何变换，换成直接作用在这份像素上，效果才与形状一致。
    let t_px = to_pixel(t, scale);
    if !t_px.is_finite() {
        return;
    }
    for_each_glyph(
        font,
        layout,
        origin,
        scale,
        |px, py, width, height, coverage| {
            let Some(mut stamp) = Pixmap::new(width, height) else {
                return;
            };
            // 覆盖率就是这一个像素格的不透明度，颜色乘上它，直接写进预乘像素。
            let alpha = color.alpha();
            for (slot, value) in stamp
                .data_mut()
                .chunks_exact_mut(4)
                .zip(coverage)
                .filter(|(_, c)| c.is_finite() && **c > 0.0)
            {
                let a = alpha * value.min(1.0);
                for (channel, part) in
                    slot.iter_mut()
                        .zip([color.red(), color.green(), color.blue()])
                {
                    *channel = (part * a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                slot[3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            cv.paste_px_with(&stamp, px, py, t_px);
        },
    );
}

/// 把像素坐标上的 `t` 换算成作用在同一份像素上的等价变换：像素先折回逻辑坐标，
/// 过一遍 `t`，再放大回像素。执行顺序就是书写的从左到右。
fn to_pixel(t: Transform, scale: f32) -> Transform {
    Transform::from_scale(1.0 / scale, 1.0 / scale)
        .post_concat(t)
        .post_concat(Transform::from_scale(scale, scale))
}

/// 逐个字形栅格化，交出它在像素坐标里的左上角、尺寸与覆盖率。
/// 空白或者根本画不出来的字不交。
pub(super) fn for_each_glyph(
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    scale: f32,
    mut emit: impl FnMut(i32, i32, u32, u32, &[f32]),
) {
    if !layout.size.is_finite()
        || layout.size <= 0.0
        || !layout.ascent.is_finite()
        || !layout.line_height.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
        || !scale.is_finite()
        || scale <= 0.0
    {
        return;
    }
    let size = layout.size.min(MAX_FONT_SIZE);
    let scale = whisker_core::geom::safe_scale(scale);
    // 字形按像素尺寸栅格化，位置也换算到像素，缩小放大都清晰。
    let glyph_scale = PxScale {
        x: size * scale,
        y: size * scale,
    };
    let face = font.font();
    let scaled = face.as_scaled(glyph_scale);
    // 复用单个覆盖率缓冲，避免逐字形重复分配堆内存。
    let mut coverage: Vec<f32> = Vec::new();
    // 落位只乘画布的缩放。字形的缩放管的是字有多大，不能再乘到位置上。
    let mut baseline = (origin.1 + layout.ascent) * scale;
    for line in &layout.lines {
        let mut x = origin.0 * scale;
        for ch in line.chars() {
            let id = scaled.font.glyph_id(ch);
            if let Some(glyph) = scaled.font.outline_glyph(ab_glyph::Glyph {
                id,
                scale: glyph_scale,
                position: ab_glyph::point(x, baseline),
            }) {
                let bounds = glyph.px_bounds();
                if !bounds.min.x.is_finite()
                    || !bounds.min.y.is_finite()
                    || !bounds.max.x.is_finite()
                    || !bounds.max.y.is_finite()
                {
                    x += scaled.h_advance(id);
                    continue;
                }
                let width = bounds.width().ceil().max(0.0) as u32;
                let height = bounds.height().ceil().max(0.0) as u32;
                if width > MAX_GLYPH_DIM || height > MAX_GLYPH_DIM {
                    x += scaled.h_advance(id);
                    continue;
                }
                let Some(len) = (width as usize).checked_mul(height as usize) else {
                    x += scaled.h_advance(id);
                    continue;
                };
                if len > 0 && len <= MAX_GLYPH_PIXELS {
                    coverage.clear();
                    coverage.resize(len, 0.0);
                    glyph.draw(|gx, gy, c| {
                        if let Some(slot) =
                            coverage.get_mut(gy as usize * width as usize + gx as usize)
                        {
                            *slot = c;
                        }
                    });
                    emit(
                        bounds.min.x.floor() as i32,
                        bounds.min.y.floor() as i32,
                        width,
                        height,
                        &coverage,
                    );
                }
            }
            x += scaled.h_advance(id);
        }
        baseline += layout.line_height * scale;
    }
}
