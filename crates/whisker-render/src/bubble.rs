//! 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。

use std::io;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    frame::Frame,
    text::{self, Font},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleStyle {
    pub fill: Color,
    pub outline: Color,
    pub text: Color,
    /// 圆角半径与四边留白，逻辑像素。
    pub radius: f32,
    pub padding: f32,
    /// 尾巴长度与半宽，逻辑像素。尾巴在底边正中，朝下指。
    pub tail_len: f32,
    pub tail_half: f32,
    /// 描边线宽。
    pub line: f32,
}

impl Default for BubbleStyle {
    fn default() -> Self {
        BubbleStyle {
            fill: Color::from_rgba8(255, 252, 244, 246),
            outline: Color::from_rgba8(74, 51, 36, 255),
            text: Color::from_rgba8(58, 42, 30, 255),
            radius: 12.0,
            padding: 10.0,
            tail_len: 14.0,
            tail_half: 9.0,
            line: 2.4,
        }
    }
}

/// 画好的气泡。`tail` 是尾巴尖在逻辑画布里的位置。
#[derive(Debug, Clone, PartialEq)]
pub struct Bubble {
    pub frame: Frame,
    pub width: f32,
    pub height: f32,
    pub tail: (f32, f32),
}

/// 生成一个气泡。`max_width` 是文字区的最大宽度，逻辑像素。
pub fn render(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
) -> io::Result<Bubble> {
    let layout = text::layout(font, font_size, text, max_width);
    let width = (layout.width + style.padding * 2.0).ceil();
    let body_height = (layout.height + style.padding * 2.0).ceil();
    let height = body_height + style.tail_len;
    let mut cv = Canvas::new(width as u32, height as u32, scale)
        .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
    let outline_w = width - style.line;
    let outline_h = body_height - style.line;
    let body = canvas::rounded_rect(
        style.line / 2.0,
        style.line / 2.0,
        outline_w + style.line / 2.0,
        outline_h + style.line / 2.0,
        style.radius,
    )
    .ok_or_else(|| io::Error::other("气泡形状非法"))?;
    let cx = width / 2.0;
    // 尾巴与对话框一起描边，接缝处才没有横线：先描一遍粗的并集轮廓，再填色盖住内线。
    // 尾巴拼不出来就只画对话框，话还是要让人看见。
    let tail = tail_path(
        cx,
        body_height - style.line,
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
    cv.outlined_union(
        shapes,
        style.fill,
        style.outline,
        style.line,
        Transform::identity(),
    );
    text::draw(
        &mut cv,
        font,
        &layout,
        (style.padding, style.padding),
        style.text,
    );
    let frame = cv.into_frame();
    Ok(Bubble {
        frame,
        width,
        height,
        tail: (cx, height),
    })
}

/// 尾巴的三角形。顶点不是有限数时拼不出来，返回 None。
fn tail_path(cx: f32, base_y: f32, len: f32, half: f32, line: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    // 略微上移起点，让尾巴根埋进对话框里，填色后看不出接缝。
    pb.move_to(cx - half, base_y - line * 1.5);
    pb.line_to(cx, base_y + len);
    pb.line_to(cx + half, base_y - line * 1.5);
    pb.close();
    pb.finish()
}
