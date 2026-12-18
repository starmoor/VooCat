//! 气泡主体轮廓、尾巴、互动箭头、提醒圆点与胶囊按钮的矢量绘制实现。

use std::io;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    text::{self, Font},
};

use super::{
    Bubble, BubbleAction, BubbleHit, BubbleKind, BubbleRect, BubbleStyle, SpeechBubble, layout,
};

/// 根据排版测量结果绘制完整气泡、文本与可选动作按钮并返回命中区。
pub(super) fn paint_bubble(
    msg: SpeechBubble<'_>,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
    max_height: Option<f32>,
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
    let outline_w = m.width - style.line;
    let outline_h = m.body_height - style.line;
    let body = canvas::rounded_rect(
        style.line / 2.0,
        style.line / 2.0,
        outline_w + style.line / 2.0,
        outline_h + style.line / 2.0,
        style.radius,
    )
    .ok_or_else(|| io::Error::other("气泡形状非法"))?;
    let cx = m.width / 2.0;
    // 尾巴与对话框一起描边，接缝处才没有横线：先描一遍粗的并集轮廓，再填色盖住内线。
    // 尾巴拼不出来就只画对话框，话还是要让人看见。
    let tail = tail_path(
        cx,
        m.body_height - style.line,
        style.tail_len,
        style.tail_half,
        style.line,
    );
    let body_ref = &body;
    let shapes_two;
    let shapes: &[&tiny_skia::Path] = if let Some(tail) = &tail {
        shapes_two = [body_ref, tail];
        &shapes_two
    } else {
        std::slice::from_ref(&body_ref)
    };
    let (fill, outline) = palette_for_kind(style, msg.kind);
    cv.outlined_union(shapes, fill, outline, style.line, Transform::identity());
    text::draw(&mut cv, font, &m.text_layout, m.text_origin, style.text);

    let mut actions = Vec::new();
    match msg.kind {
        BubbleKind::Passive => {}
        BubbleKind::Interactive => {
            draw_interactive_chevron(
                &mut cv,
                m.width - style.padding - 3.5,
                m.body_height * 0.5 - 1.0,
            );
        }
        BubbleKind::AckRequired => {
            let dot_x = style.padding + 3.8;
            let dot_y = layout::ACK_PAD_TOP + m.text_layout.line_height * 0.44;
            draw_ack_dot(&mut cv, dot_x, dot_y);
            if let (Some(btn_rect), Some(btn_layout)) = (m.btn_rect, &m.btn_layout) {
                draw_ack_button(&mut cv, font, btn_rect, btn_layout);
                actions.push(BubbleHit {
                    action: BubbleAction::Ack,
                    rect: btn_rect,
                });
            }
            if let (Some(snz_rect), Some(snz_layout)) = (m.snooze_rect, &m.snooze_layout) {
                draw_snooze_button(&mut cv, font, snz_rect, snz_layout);
                actions.push(BubbleHit {
                    action: BubbleAction::Snooze,
                    rect: snz_rect,
                });
            }
        }
    }

    Ok(Bubble {
        frame: cv.into_frame(),
        width: m.width,
        height: m.height,
        body_height: m.body_height,
        tail: (cx, m.height),
        actions,
    })
}

fn palette_for_kind(style: &BubbleStyle, kind: BubbleKind) -> (Color, Color) {
    match kind {
        BubbleKind::Passive => (style.fill, style.outline),
        BubbleKind::Interactive => (
            Color::from_rgba8(255, 251, 240, 255),
            Color::from_rgba8(116, 76, 46, 255),
        ),
        BubbleKind::AckRequired => (
            Color::from_rgba8(255, 247, 230, 255),
            Color::from_rgba8(178, 86, 34, 255),
        ),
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

/// 尾巴的三角形。顶点不是有限数时拼不出来，返回 None。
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
