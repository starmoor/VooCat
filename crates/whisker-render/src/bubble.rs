//! 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。
//!
//! 子模块导航：文本折行与尺寸排版 `layout`。

mod layout;
#[cfg(test)]
mod tests;

use std::io;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    frame::Frame,
    text::{self, Font},
};

pub(crate) use layout::fit_font_size;

/// 发言气泡的交互档位（决策 #12）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BubbleKind {
    /// 默认自动消失的普通气泡；与既有 `bubble::render` 像素完全一致。
    #[default]
    Passive,
    /// 带克制可互动提示的气泡（整个 `bubble_rect` 可作为点击入口）。
    Interactive,
    /// 需点击确认才消失的提醒气泡（底部内置「知道了」胶囊按钮，可选并排次按钮，命中区域在 `actions` 中）。
    AckRequired,
}

impl BubbleKind {
    /// 解析命令行或配置里的气泡档位名称。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "passive" => Some(Self::Passive),
            "interactive" => Some(Self::Interactive),
            "ack" | "ack-required" | "ack_required" => Some(Self::AckRequired),
            _ => None,
        }
    }
}

/// 一条待渲染的发言气泡内容与交互档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechBubble<'a> {
    pub text: &'a str,
    pub kind: BubbleKind,
    /// 仅在 `BubbleKind::AckRequired` 生效的可选次按钮文案（如 `"稍后10分"`）。
    pub snooze_label: Option<&'a str>,
}

impl<'a> SpeechBubble<'a> {
    pub const fn new(text: &'a str, kind: BubbleKind) -> Self {
        Self {
            text,
            kind,
            snooze_label: None,
        }
    }

    /// 为 `AckRequired` 提醒气泡附加并排次按钮（例如 `"稍后10分"`）。
    pub const fn with_snooze(mut self, label: &'a str) -> Self {
        self.snooze_label = Some(label);
        self
    }
}

/// 逻辑画布内的气泡主体或按钮命中矩形（单位：逻辑像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BubbleRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> f32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn is_empty(self) -> bool {
        !self.w.is_finite() || !self.h.is_finite() || self.w <= 0.0 || self.h <= 0.0
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    pub fn contains_rect(self, inner: Self) -> bool {
        !inner.is_empty()
            && inner.x >= self.x
            && inner.y >= self.y
            && inner.right() <= self.right()
            && inner.bottom() <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub const fn translated(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
    }
}

/// 气泡内可点击动作按钮的语义标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BubbleAction {
    /// 点击「知道了」确认按钮，关闭需确认的提醒气泡。
    Ack,
    /// 点击「稍后10分」等次按钮，延迟提醒并关闭当前气泡。
    Snooze,
}

/// 气泡内单个可点击动作控件的命中区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleHit {
    pub action: BubbleAction,
    pub rect: BubbleRect,
}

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

/// 画好的气泡。`tail` 是尾巴尖在局部逻辑画布里的位置，`body_height` 不含向下尾巴。
#[derive(Debug, Clone, PartialEq)]
pub struct Bubble {
    pub frame: Frame,
    pub width: f32,
    pub height: f32,
    pub body_height: f32,
    pub tail: (f32, f32),
    pub actions: Vec<BubbleHit>,
}

/// 生成一个默认普通气泡。`max_width` 是内容区的最大宽度，逻辑像素。
pub fn render(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
) -> io::Result<Bubble> {
    render_with_kind(
        text,
        font,
        font_size,
        max_width,
        scale,
        style,
        BubbleKind::Passive,
    )
}

/// 按指定交互档位生成气泡。`BubbleKind::Passive` 与既有 `render` 像素 100% 一致。
pub fn render_with_kind(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
    kind: BubbleKind,
) -> io::Result<Bubble> {
    render_with_kind_bounded(text, font, font_size, max_width, scale, style, kind, None)
}

/// 按 `SpeechBubble`（含交互档位与可选次按钮文案）生成气泡。
/// 当 `snooze_label` 为 `None` 时与 `render_with_kind` 像素 100% 一致。
pub fn render_speech(
    msg: SpeechBubble<'_>,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
) -> io::Result<Bubble> {
    render_speech_bounded(msg, font, font_size, max_width, scale, style, None)
}

/// 与 `render_with_kind` 相同，但允许为 `AckRequired` 指定逻辑总高上限以保证底部确认按钮留在画布内。
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_with_kind_bounded(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
    kind: BubbleKind,
    max_height: Option<f32>,
) -> io::Result<Bubble> {
    render_speech_bounded(
        SpeechBubble::new(text, kind),
        font,
        font_size,
        max_width,
        scale,
        style,
        max_height,
    )
}

/// 与 `render_speech` 相同，但允许为 `AckRequired` 指定逻辑总高上限以保证底部按钮留在画布内。
#[allow(clippy::too_many_arguments)]
pub fn render_speech_bounded(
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
