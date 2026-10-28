//! 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。

use std::io;

use tiny_skia::{Color, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    frame::Frame,
    text::{self, Font},
};

/// `Interactive` 档位右侧为极简指示箭头预留的逻辑宽度。
const CHEVRON_RESERVE: f32 = 11.0;
/// `AckRequired` 档位左侧为提醒小圆点预留的逻辑宽度。
const DOT_RESERVE: f32 = 11.0;
/// `AckRequired` 档位确认胶囊按钮文案与几何参数（逻辑像素）。
const ACK_LABEL: &str = "知道了";
const ACK_BTN_FONT_SIZE: f32 = 11.0;
const ACK_BTN_HEIGHT: f32 = 20.0;
const ACK_BTN_MIN_WIDTH: f32 = 68.0;
const ACK_BTN_PAD_X: f32 = 22.0;
const ACK_BTN_GAP: f32 = 5.0;
const ACK_PAD_TOP: f32 = 8.0;
const ACK_PAD_BOTTOM: f32 = 7.0;

/// 发言气泡的交互档位（决策 #12）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BubbleKind {
    /// 默认自动消失的普通气泡；与既有 `bubble::render` 像素完全一致。
    #[default]
    Passive,
    /// 带克制可互动提示的气泡（整个 `bubble_rect` 可作为点击入口）。
    Interactive,
    /// 需点击确认才消失的提醒气泡（底部内置「知道了」胶囊按钮，命中区域在 `actions` 中）。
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
}

impl<'a> SpeechBubble<'a> {
    pub const fn new(text: &'a str, kind: BubbleKind) -> Self {
        Self { text, kind }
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

struct MeasuredBubble {
    text_layout: text::Layout,
    btn_layout: Option<text::Layout>,
    width: f32,
    body_height: f32,
    height: f32,
    text_origin: (f32, f32),
    btn_rect: Option<BubbleRect>,
}

fn measure(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    style: &BubbleStyle,
    kind: BubbleKind,
) -> MeasuredBubble {
    match kind {
        BubbleKind::Passive => {
            let text_layout = text::layout(font, font_size, text, max_width);
            let width = (text_layout.width + style.padding * 2.0).ceil();
            let body_height = (text_layout.height + style.padding * 2.0).ceil();
            MeasuredBubble {
                text_layout,
                btn_layout: None,
                width,
                body_height,
                height: body_height + style.tail_len,
                text_origin: (style.padding, style.padding),
                btn_rect: None,
            }
        }
        BubbleKind::Interactive => {
            let text_max_w = (max_width - CHEVRON_RESERVE).max(16.0);
            let text_layout = text::layout(font, font_size, text, text_max_w);
            let width = (text_layout.width + CHEVRON_RESERVE + style.padding * 2.0).ceil();
            let body_height = (text_layout.height + style.padding * 2.0).ceil();
            MeasuredBubble {
                text_layout,
                btn_layout: None,
                width,
                body_height,
                height: body_height + style.tail_len,
                text_origin: (style.padding, style.padding),
                btn_rect: None,
            }
        }
        BubbleKind::AckRequired => {
            let text_max_w = (max_width - DOT_RESERVE).max(16.0);
            let text_layout = text::layout(font, font_size, text, text_max_w);
            let btn_layout = text::layout(font, ACK_BTN_FONT_SIZE, ACK_LABEL, max_width.max(32.0));
            let btn_w = (btn_layout.width + ACK_BTN_PAD_X)
                .max(ACK_BTN_MIN_WIDTH)
                .min(max_width.max(ACK_BTN_MIN_WIDTH));
            let content_w = (text_layout.width + DOT_RESERVE).max(btn_w);
            let width = (content_w + style.padding * 2.0).ceil();
            let body_height =
                (ACK_PAD_TOP + text_layout.height + ACK_BTN_GAP + ACK_BTN_HEIGHT + ACK_PAD_BOTTOM)
                    .ceil();
            let btn_x = ((width - btn_w) * 0.5).floor();
            let btn_y = body_height - ACK_PAD_BOTTOM - ACK_BTN_HEIGHT;
            MeasuredBubble {
                text_layout,
                btn_layout: Some(btn_layout),
                width,
                body_height,
                height: body_height + style.tail_len,
                text_origin: (style.padding + DOT_RESERVE, ACK_PAD_TOP),
                btn_rect: Some(BubbleRect::new(btn_x, btn_y, btn_w, ACK_BTN_HEIGHT)),
            }
        }
    }
}

/// 在 `[11.0, 15.0]` 之间挑出能塞进 `budget` 高度的最大字号；只排版不栅格化。
pub(crate) fn fit_font_size(
    text: &str,
    font: &Font,
    max_width: f32,
    budget: f32,
    style: &BubbleStyle,
    kind: BubbleKind,
) -> f32 {
    let mut size = 15.0;
    loop {
        if measure(text, font, size, max_width, style, kind).height <= budget || size <= 11.0 {
            return size;
        }
        size -= 1.0;
    }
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
    let m = measure(text, font, font_size, max_width, style, kind);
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
    let (fill, outline) = palette_for_kind(style, kind);
    cv.outlined_union(shapes, fill, outline, style.line, Transform::identity());
    text::draw(&mut cv, font, &m.text_layout, m.text_origin, style.text);

    let mut actions = Vec::new();
    match kind {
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
            let dot_y = ACK_PAD_TOP + m.text_layout.line_height * 0.44;
            draw_ack_dot(&mut cv, dot_x, dot_y);
            if let (Some(btn_rect), Some(btn_layout)) = (m.btn_rect, &m.btn_layout) {
                draw_ack_button(&mut cv, font, btn_rect, btn_layout);
                actions.push(BubbleHit {
                    action: BubbleAction::Ack,
                    rect: btn_rect,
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

/// 在需确认提醒气泡底部绘制暖棕橘胶囊按钮与居中文案。
fn draw_ack_button(cv: &mut Canvas, font: &Font, rect: BubbleRect, label: &text::Layout) {
    if let Some(pill) =
        canvas::rounded_rect(rect.x, rect.y, rect.right(), rect.bottom(), rect.h * 0.5)
    {
        cv.outlined(
            &pill,
            Color::from_rgba8(184, 84, 30, 255),
            Color::from_rgba8(138, 60, 18, 170),
            1.0,
            Transform::identity(),
        );
    }
    let glyph_h = label.line_height / 1.3;
    let tx = rect.x + (rect.w - label.width) * 0.5;
    let ty = rect.y + (rect.h - glyph_h) * 0.5 - 0.5;
    text::draw(
        cv,
        font,
        label,
        (tx, ty),
        Color::from_rgba8(255, 253, 249, 255),
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubble_kind_parse_and_rect_helpers() {
        assert_eq!(BubbleKind::default(), BubbleKind::Passive);
        assert_eq!(BubbleKind::parse("passive"), Some(BubbleKind::Passive));
        assert_eq!(
            BubbleKind::parse("INTERACTIVE"),
            Some(BubbleKind::Interactive)
        );
        assert_eq!(BubbleKind::parse("ack"), Some(BubbleKind::AckRequired));
        assert_eq!(
            BubbleKind::parse("ack-required"),
            Some(BubbleKind::AckRequired)
        );
        assert_eq!(
            BubbleKind::parse("ack_required"),
            Some(BubbleKind::AckRequired)
        );
        assert_eq!(BubbleKind::parse("unknown"), None);

        let outer = BubbleRect::new(10.0, 20.0, 100.0, 60.0);
        let inner = BubbleRect::new(26.0, 50.0, 68.0, 20.0);
        assert!(outer.contains(50.0, 55.0));
        assert!(!outer.contains(110.0, 55.0));
        assert!(outer.contains_rect(inner));
        assert!(!outer.contains_rect(BubbleRect::new(0.0, 0.0, 0.0, 10.0)));
        assert_eq!(
            inner.translated(4.0, -5.0),
            BubbleRect::new(30.0, 45.0, 68.0, 20.0)
        );
    }

    #[test]
    fn passive_matches_render_and_three_kinds_are_distinct() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let style = BubbleStyle::default();
        let plain = render("喵~", &font, 15.0, 160.0, 1.0, &style).unwrap();
        let passive =
            render_with_kind("喵~", &font, 15.0, 160.0, 1.0, &style, BubbleKind::Passive).unwrap();
        assert_eq!(plain, passive);
        assert!(passive.actions.is_empty());

        let inter = render_with_kind(
            "要不要歇会儿？",
            &font,
            14.0,
            160.0,
            1.0,
            &style,
            BubbleKind::Interactive,
        )
        .unwrap();
        let passive_same = render("要不要歇会儿？", &font, 14.0, 160.0, 1.0, &style).unwrap();
        assert_ne!(inter.frame.rgba, passive_same.frame.rgba);
        assert!(inter.width > passive_same.width);
        assert!(inter.actions.is_empty());

        let ack = render_with_kind(
            "到点吃药啦，记得喝温水",
            &font,
            13.0,
            160.0,
            1.0,
            &style,
            BubbleKind::AckRequired,
        )
        .unwrap();
        assert_eq!(ack.actions.len(), 1);
        assert_eq!(ack.actions[0].action, BubbleAction::Ack);
        let body = BubbleRect::new(0.0, 0.0, ack.width, ack.body_height);
        assert!(body.contains_rect(ack.actions[0].rect));
        assert!(
            ack.height <= 86.0,
            "短提醒气泡应能装进 96px 气泡区：{}",
            ack.height
        );
    }
}
