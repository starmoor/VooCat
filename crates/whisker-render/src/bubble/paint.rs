//! 气泡主体轮廓、尾巴、互动箭头、提醒圆点、微边框皮肤与胶囊按钮的矢量绘制实现。

use std::io;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    text::{self, Font},
};

use super::{
    Bubble, BubbleAction, BubbleHit, BubbleKind, BubbleRect, BubbleSkin, BubbleStyle, SpeechBubble,
    layout,
};

/// 根据排版测量结果、皮肤、可选水平尾尖偏移与尾巴附着边绘制完整气泡并返回命中区。
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_bubble_with_options(
    msg: SpeechBubble<'_>,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
    max_height: Option<f32>,
    skin: BubbleSkin,
    tail_x: Option<f32>,
    tail_side: super::BubbleTailSide,
) -> io::Result<Bubble> {
    let style = &layout::sanitize_style(style);
    let m = layout::measure(
        msg.text,
        font,
        font_size,
        max_width,
        style,
        msg.kind,
        msg.snooze_label,
        max_height,
    );
    let mut cv = Canvas::new(m.width as u32, m.height as u32, scale)
        .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
    let y_off = match tail_side {
        super::BubbleTailSide::Bottom => 0.0,
        super::BubbleTailSide::Top => style.tail_len,
    };
    let outline_w = m.width - style.line;
    let outline_h = m.body_height - style.line;
    let body = canvas::rounded_rect(
        style.line / 2.0,
        y_off + style.line / 2.0,
        outline_w + style.line / 2.0,
        y_off + outline_h + style.line / 2.0,
        style.radius,
    )
    .ok_or_else(|| io::Error::other("气泡形状非法"))?;
    let cx = match tail_x.filter(|v| v.is_finite()) {
        Some(x) => {
            let min_x = style.radius + style.tail_half;
            let max_x = m.width - style.radius - style.tail_half;
            if max_x >= min_x {
                x.clamp(min_x, max_x)
            } else {
                m.width / 2.0
            }
        }
        None => m.width / 2.0,
    };
    // 尾巴与对话框一起描边，接缝处才没有横线：先描一遍粗的并集轮廓，再填色盖住内线。
    // 尾巴拼不出来就只画对话框，话还是要让人看见。
    let (tail, tail_tip) = match tail_side {
        super::BubbleTailSide::Bottom => (
            tail_path(
                cx,
                m.body_height - style.line,
                style.tail_len,
                style.tail_half,
                style.line,
            ),
            (cx, m.height),
        ),
        super::BubbleTailSide::Top => (
            tail_path_top(
                cx,
                y_off + style.line,
                style.tail_len,
                style.tail_half,
                style.line,
            ),
            (cx, 0.0),
        ),
    };
    let body_ref = &body;
    let shapes_two;
    let shapes: &[&tiny_skia::Path] = if let Some(tail) = &tail {
        shapes_two = [body_ref, tail];
        &shapes_two
    } else {
        std::slice::from_ref(&body_ref)
    };
    let (fill, outline, text_color) = palette_for_skin_and_kind(style, msg.kind, skin);
    cv.outlined_union(shapes, fill, outline, style.line, Transform::identity());
    draw_skin_accents(&mut cv, skin, style, m.width, m.body_height, y_off);
    text::draw(
        &mut cv,
        font,
        &m.text_layout,
        (m.text_origin.0, m.text_origin.1 + y_off),
        text_color,
    );

    let mut actions = Vec::new();
    match msg.kind {
        BubbleKind::Passive => {}
        BubbleKind::Interactive => {
            draw_interactive_chevron(
                &mut cv,
                m.width - style.padding - 3.5,
                y_off + m.body_height * 0.5 - 1.0,
            );
        }
        BubbleKind::AckRequired => {
            let dot_x = style.padding + 3.8;
            let dot_y = y_off + layout::ACK_PAD_TOP + m.text_layout.line_height * 0.44;
            draw_ack_dot(&mut cv, dot_x, dot_y);
            if let (Some(btn_rect), Some(btn_layout)) = (m.btn_rect, &m.btn_layout) {
                let shifted = btn_rect.translated(0.0, y_off);
                draw_ack_button(&mut cv, font, shifted, btn_layout);
                actions.push(BubbleHit {
                    action: BubbleAction::Ack,
                    rect: shifted,
                });
            }
            if let (Some(snz_rect), Some(snz_layout)) = (m.snooze_rect, &m.snooze_layout) {
                let shifted = snz_rect.translated(0.0, y_off);
                draw_snooze_button(&mut cv, font, shifted, snz_layout);
                actions.push(BubbleHit {
                    action: BubbleAction::Snooze,
                    rect: shifted,
                });
            }
        }
    }

    Ok(Bubble {
        frame: cv.into_frame(),
        width: m.width,
        height: m.height,
        body_height: m.body_height,
        tail: tail_tip,
        actions,
    })
}

fn palette_for_skin_and_kind(
    style: &BubbleStyle,
    kind: BubbleKind,
    skin: BubbleSkin,
) -> (Color, Color, Color) {
    match skin {
        BubbleSkin::Default => match kind {
            BubbleKind::Passive => (style.fill, style.outline, style.text),
            BubbleKind::Interactive => (
                Color::from_rgba8(255, 251, 240, 255),
                Color::from_rgba8(116, 76, 46, 255),
                style.text,
            ),
            BubbleKind::AckRequired => (
                Color::from_rgba8(255, 247, 230, 255),
                Color::from_rgba8(178, 86, 34, 255),
                style.text,
            ),
        },
        BubbleSkin::WarmNote => (
            Color::from_rgba8(255, 245, 224, 250),
            Color::from_rgba8(146, 102, 62, 255),
            Color::from_rgba8(74, 51, 36, 255),
        ),
        BubbleSkin::Starlight => (
            Color::from_rgba8(38, 46, 74, 244),
            Color::from_rgba8(148, 166, 212, 255),
            Color::from_rgba8(236, 240, 250, 255),
        ),
    }
}

/// 在暖杏便签或星夜微光气泡边角绘制克制微纹理装饰；默认皮肤严格无额外绘制。
fn draw_skin_accents(
    cv: &mut Canvas,
    skin: BubbleSkin,
    style: &BubbleStyle,
    w: f32,
    body_h: f32,
    y_off: f32,
) {
    match skin {
        BubbleSkin::Default => {}
        BubbleSkin::WarmNote => {
            // 左上角柔和胶带条与极细底边纸纹线
            let tape_x = style.line + 6.0;
            let tape_y = y_off + style.line + 2.0;
            if let Some(tape) =
                canvas::rounded_rect(tape_x, tape_y, tape_x + 15.0, tape_y + 4.2, 2.0)
            {
                cv.fill(
                    &tape,
                    Color::from_rgba8(232, 198, 146, 165),
                    Transform::identity(),
                );
            }
            let mut rule = PathBuilder::new();
            rule.move_to(style.padding, y_off + body_h - style.line - 3.6);
            rule.line_to(w - style.padding, y_off + body_h - style.line - 3.6);
            if let Some(rule) = rule.finish() {
                cv.stroke(
                    &rule,
                    Color::from_rgba8(196, 158, 114, 72),
                    1.0,
                    Transform::identity(),
                );
            }
        }
        BubbleSkin::Starlight => {
            // 右上角微淡星芒与左上角小星尘点（紧贴内角留白区，避免触碰文字）
            let sx = w - style.line - 6.8;
            let sy = y_off + style.line + 6.2;
            draw_sparkle(cv, sx, sy, 2.8, Color::from_rgba8(252, 232, 168, 220));
            if let Some(dot) =
                PathBuilder::from_circle(style.line + 6.0, y_off + style.line + 5.8, 1.2)
            {
                cv.fill(
                    &dot,
                    Color::from_rgba8(186, 206, 248, 175),
                    Transform::identity(),
                );
            }
        }
    }
}

fn draw_sparkle(cv: &mut Canvas, cx: f32, cy: f32, r: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - r);
    pb.quad_to(cx, cy, cx + r, cy);
    pb.quad_to(cx, cy, cx, cy + r);
    pb.quad_to(cx, cy, cx - r, cy);
    pb.quad_to(cx, cy, cx, cy - r);
    pb.close();
    if let Some(path) = pb.finish() {
        cv.fill(&path, color, Transform::identity());
    }
}

/// 在可互动气泡右侧画一枚极简几何小箭头，不依赖字体字形。
fn draw_interactive_chevron(cv: &mut Canvas, tip_x: f32, cy: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(tip_x - 3.2, cy - 3.6);
    pb.line_to(tip_x, cy);
    pb.line_to(tip_x - 3.2, cy + 3.6);
    if let Some(path) = pb.finish() {
        cv.stroke(
            &path,
            Color::from_rgba8(176, 102, 48, 225),
            1.6,
            Transform::identity(),
        );
    }
}

/// 在需确认提醒气泡首行左侧画柔和暖橘提醒圆点与微光圈。
fn draw_ack_dot(cv: &mut Canvas, cx: f32, cy: f32) {
    if let Some(halo) = PathBuilder::from_circle(cx, cy, 4.6) {
        cv.fill(
            &halo,
            Color::from_rgba8(217, 98, 42, 56),
            Transform::identity(),
        );
    }
    if let Some(dot) = PathBuilder::from_circle(cx, cy, 2.7) {
        cv.fill(
            &dot,
            Color::from_rgba8(204, 84, 30, 255),
            Transform::identity(),
        );
    }
}

/// 在需确认提醒气泡底部绘制胶囊按钮与居中文案（主按钮与次按钮共用几何逻辑）。
fn draw_pill_button(
    cv: &mut Canvas,
    font: &Font,
    rect: BubbleRect,
    label: &text::Layout,
    fill: Color,
    outline: Color,
    text_color: Color,
) {
    if let Some(pill) =
        canvas::rounded_rect(rect.x, rect.y, rect.right(), rect.bottom(), rect.h * 0.5)
    {
        cv.outlined(&pill, fill, outline, 1.0, Transform::identity());
    }
    let glyph_h = label.line_height / 1.3;
    let tx = rect.x + (rect.w - label.width) * 0.5;
    let ty = rect.y + (rect.h - glyph_h) * 0.5 - 0.5;
    text::draw(cv, font, label, (tx, ty), text_color);
}

/// 在需确认提醒气泡底部绘制暖棕橘主胶囊按钮（「知道了」）。
fn draw_ack_button(cv: &mut Canvas, font: &Font, rect: BubbleRect, label: &text::Layout) {
    draw_pill_button(
        cv,
        font,
        rect,
        label,
        Color::from_rgba8(184, 84, 30, 255),
        Color::from_rgba8(138, 60, 18, 170),
        Color::from_rgba8(255, 253, 249, 255),
    );
}

/// 在需确认提醒气泡底部绘制柔和暖米色次胶囊按钮（如「稍后10分」）。
fn draw_snooze_button(cv: &mut Canvas, font: &Font, rect: BubbleRect, label: &text::Layout) {
    draw_pill_button(
        cv,
        font,
        rect,
        label,
        Color::from_rgba8(255, 252, 244, 255),
        Color::from_rgba8(178, 86, 34, 210),
        Color::from_rgba8(138, 60, 18, 255),
    );
}

/// 朝下指的尾巴三角形。顶点不是有限数时拼不出来，返回 None。
fn tail_path(cx: f32, base_y: f32, len: f32, half: f32, line: f32) -> Option<tiny_skia::Path> {
    if len <= 0.0 || half <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    // 略微上移起点，让尾巴根埋进对话框里，填色后看不出接缝。
    pb.move_to(cx - half, base_y - line * 1.5);
    pb.line_to(cx, base_y + len);
    pb.line_to(cx + half, base_y - line * 1.5);
    pb.close();
    pb.finish()
}

/// 朝上指的尾巴三角形（独立气泡贴近屏幕上缘翻至猫下方时使用）。
fn tail_path_top(cx: f32, base_y: f32, len: f32, half: f32, line: f32) -> Option<tiny_skia::Path> {
    if len <= 0.0 || half <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    // 略微下移起点，让尾巴根埋进对话框里，填色后看不出接缝。
    pb.move_to(cx - half, base_y + line * 1.5);
    pb.line_to(cx, (base_y - len).max(0.0));
    pb.line_to(cx + half, base_y + line * 1.5);
    pb.close();
    pb.finish()
}
