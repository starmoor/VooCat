//! macOS 15 风格 UI 基础矢量图元：柔和多层投影、外扩镂空投影、分组卡片、细分隔线、输入框描边与勾选符号。

use tiny_skia::{BlendMode, Color, FillRule, Paint, Path, PathBuilder, Pixmap, Transform};

use crate::canvas::{self, Canvas};

use super::{InputSpec, Theme, UiRect, hairline, rgba_color};

/// 柔和投影参数。
#[derive(Debug, Clone, Copy)]
pub struct ShadowSpec {
    pub layers: u32,
    pub spread: f32,
    pub offset_y: f32,
    pub max_alpha: f32,
}

const MAX_SHADOW_LAYERS: u32 = 32;

fn valid_shadow_rect(rect: UiRect, radius: f32) -> bool {
    rect.x.is_finite()
        && rect.y.is_finite()
        && rect.w.is_finite()
        && rect.h.is_finite()
        && rect.w > 0.0
        && rect.h > 0.0
        && radius.is_finite()
        && radius >= 0.0
}

fn valid_shadow_spec(spec: ShadowSpec) -> bool {
    spec.layers > 0
        && spec.max_alpha.is_finite()
        && spec.max_alpha > 0.0
        && spec.spread.is_finite()
        && spec.spread >= 0.0
        && spec.offset_y.is_finite()
}

fn for_each_shadow_layer(
    rect: UiRect,
    radius: f32,
    spec: ShadowSpec,
    mut emit: impl FnMut(&Path, Color),
) {
    if !valid_shadow_rect(rect, radius) || !valid_shadow_spec(spec) {
        return;
    }
    let layers = spec.layers.min(MAX_SHADOW_LAYERS);
    let n = layers as f32;
    for i in (1..=layers).rev() {
        let t = i as f32 / n;
        let expand = spec.spread * t;
        let dy = spec.offset_y * t;
        let falloff = (1.0 - t) * (1.0 - t) * 0.78 + 0.04;
        let alpha = (spec.max_alpha * falloff / (n * 0.42)).clamp(0.0, 0.35);
        let Some(color) = Color::from_rgba(0.0, 0.0, 0.0, alpha) else {
            continue;
        };
        if let Some(path) = canvas::rounded_rect(
            rect.x - expand,
            rect.y + dy - expand * 0.65,
            rect.right() + expand,
            rect.bottom() + dy + expand,
            radius + expand * 0.75,
        ) {
            emit(&path, color);
        }
    }
}

/// 叠加多层外扩圆角矩形，模拟 macOS 15 柔和克制的环境投影与接触投影。
pub fn draw_soft_shadow(cv: &mut Canvas, rect: UiRect, radius: f32, spec: ShadowSpec) {
    for_each_shadow_layer(rect, radius, spec, |path, color| {
        cv.fill(path, color, Transform::identity());
    });
}

/// 在离屏像素图中绘制多层投影并挖空 `rect` 内部，避免半透明弹出面板下渗出黑色阴影发灰。
pub fn draw_outer_shadow(cv: &mut Canvas, rect: UiRect, radius: f32, specs: &[ShadowSpec]) {
    if !valid_shadow_rect(rect, radius) || !specs.iter().copied().any(valid_shadow_spec) {
        return;
    }
    let (pw, ph) = cv.pixel_size();
    let Some(mut pm) = Pixmap::new(pw, ph) else {
        return;
    };
    let t = Transform::from_scale(cv.scale(), cv.scale());
    for &spec in specs {
        for_each_shadow_layer(rect, radius, spec, |path, color| {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(color);
            pm.fill_path(path, &paint, FillRule::Winding, t, None);
        });
    }
    if let Some(hole) = canvas::rounded_rect(rect.x, rect.y, rect.right(), rect.bottom(), radius) {
        let clear = Paint {
            blend_mode: BlendMode::Clear,
            anti_alias: true,
            ..Paint::default()
        };
        pm.fill_path(&hole, &clear, FillRule::Winding, t, None);
    }
    cv.paste(&pm, 0.0, 0.0);
}

/// 绘制内缩半线宽的圆角细描边，避免边缘被裁切或发虚。
pub fn draw_rounded_stroke(cv: &mut Canvas, rect: UiRect, radius: f32, width: f32, color: [u8; 4]) {
    if !width.is_finite() || width <= 0.0 || rect.w <= width || rect.h <= width {
        return;
    }
    let inset = width * 0.5;
    if let Some(path) = canvas::rounded_rect(
        rect.x + inset,
        rect.y + inset,
        rect.right() - inset,
        rect.bottom() - inset,
        (radius - inset).max(0.0),
    ) {
        cv.stroke(&path, rgba_color(color), width, Transform::identity());
    }
}

/// 绘制实心圆角矩形。
pub fn draw_rounded_fill(cv: &mut Canvas, rect: UiRect, radius: f32, color: [u8; 4]) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    if let Some(path) = canvas::rounded_rect(rect.x, rect.y, rect.right(), rect.bottom(), radius) {
        cv.fill(&path, rgba_color(color), Transform::identity());
    }
}

/// 绘制底部 1px 微弱接触阴影线，还原 macOS 15 控件轻盈的立体层次。
pub fn draw_bottom_shade(cv: &mut Canvas, rect: UiRect, radius: f32, color: [u8; 4]) {
    if !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.w.is_finite()
        || !rect.h.is_finite()
        || rect.w < 3.0
        || rect.h <= 0.0
    {
        return;
    }
    let r = if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    };
    let w = hairline(cv.scale());
    let inset = r.min(rect.w * 0.25).max(1.5);
    let y = rect.bottom() - w * 0.5;
    let mut pb = PathBuilder::new();
    pb.move_to(rect.x + inset, y);
    pb.line_to(rect.right() - inset, y);
    if let Some(path) = pb.finish() {
        cv.stroke(&path, rgba_color(color), w, Transform::identity());
    }
}

/// 绘制 macOS 15 分组内嵌卡片（浅色扁平内嵌无外投影、深色保留轻微接触投影 + 卡片填充 + 1px 细描边）。
pub fn draw_card(cv: &mut Canvas, rect: UiRect, radius: f32, theme: &Theme) {
    let hl = hairline(cv.scale());
    if theme.is_dark() {
        draw_soft_shadow(
            cv,
            rect,
            radius,
            ShadowSpec {
                layers: 3,
                spread: 2.2,
                offset_y: 1.0,
                max_alpha: 0.24,
            },
        );
    }
    draw_rounded_fill(cv, rect, radius, theme.card_bg);
    draw_rounded_stroke(cv, rect, radius, hl, theme.card_border);
}

/// 绘制水平细分隔线（使用当前主题默认分割线色）。
pub fn draw_divider(cv: &mut Canvas, x0: f32, x1: f32, y: f32, theme: &Theme) {
    draw_divider_with_color(cv, x0, x1, y, theme.divider);
}

/// 按指定 RGBA 颜色绘制水平细分隔线。
pub fn draw_divider_with_color(cv: &mut Canvas, x0: f32, x1: f32, y: f32, color: [u8; 4]) {
    if !x0.is_finite() || !x1.is_finite() || !y.is_finite() || x1 <= x0 {
        return;
    }
    let hl = hairline(cv.scale());
    let snapped_y = (y * cv.scale()).floor() / cv.scale() + hl * 0.5;
    let mut pb = PathBuilder::new();
    pb.move_to(x0, snapped_y);
    pb.line_to(x1, snapped_y);
    if let Some(path) = pb.finish() {
        cv.stroke(&path, rgba_color(color), hl, Transform::identity());
    }
}

/// 绘制圆角输入框/列表外框（支持聚焦蓝色光晕与禁用底色）。
pub fn draw_input_frame(cv: &mut Canvas, spec: InputSpec, theme: &Theme) {
    let r = spec.rect;
    if r.w <= 2.0 || r.h <= 2.0 {
        return;
    }
    let rad = theme.radius_input;
    let hl = hairline(cv.scale());
    if spec.focused && spec.enabled {
        let halo = UiRect::new(r.x - 1.8, r.y - 1.8, r.w + 3.6, r.h + 3.6);
        draw_rounded_stroke(cv, halo, rad + 1.8, 2.4, theme.input_focus_ring);
    }
    let fill = if spec.enabled {
        theme.input_bg
    } else {
        theme.input_disabled_bg
    };
    draw_rounded_fill(cv, r, rad, fill);
    if spec.focused && spec.enabled {
        draw_rounded_stroke(cv, r, rad, (hl * 1.35).max(1.0), theme.accent);
    } else {
        draw_rounded_stroke(cv, r, rad, hl, theme.input_border);
        if spec.enabled {
            draw_bottom_shade(cv, r, rad, theme.input_border_bottom);
        }
    }
}

/// 绘制居中矢量勾选符号（`✓`），用于菜单勾选与紧凑复选框。
pub fn draw_checkmark(cv: &mut Canvas, cx: f32, cy: f32, size: f32, stroke_w: f32, color: [u8; 4]) {
    if !cx.is_finite()
        || !cy.is_finite()
        || !size.is_finite()
        || size <= 0.0
        || !stroke_w.is_finite()
        || stroke_w <= 0.0
    {
        return;
    }
    let half = size * 0.5;
    let mut pb = PathBuilder::new();
    pb.move_to(cx - half * 0.85, cy + half * 0.04);
    pb.line_to(cx - half * 0.18, cy + half * 0.68);
    pb.line_to(cx + half * 0.90, cy - half * 0.62);
    if let Some(path) = pb.finish() {
        cv.stroke(&path, rgba_color(color), stroke_w, Transform::identity());
    }
}
