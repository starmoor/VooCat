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

fn safe_nonneg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

fn sanitize_style(style: &BubbleStyle) -> BubbleStyle {
    BubbleStyle {
        radius: safe_nonneg(style.radius),
        padding: safe_nonneg(style.padding),
        tail_len: safe_nonneg(style.tail_len),
        tail_half: safe_nonneg(style.tail_half),
        line: safe_nonneg(style.line),
        ..*style
    }
}

fn truncate_layout(layout: &mut text::Layout, font: &Font, max_lines: usize, max_width: f32) {
    layout.lines.truncate(max_lines);
    if let Some(last) = layout.lines.last_mut() {
        let mut candidate = last.trim_end().to_string();
        loop {
            let with_ellipsis = format!("{candidate}…");
            let w = text::layout(font, layout.size, &with_ellipsis, 1e6).width;
            if w <= max_width || candidate.is_empty() {
                *last = with_ellipsis;
                break;
            }
            candidate.pop();
        }
    }
    layout.width = layout
        .lines
        .iter()
        .map(|line| text::layout(font, layout.size, line, 1e6).width)
        .fold(0.0_f32, f32::max);
    layout.height = layout.lines.len() as f32 * layout.line_height;
}

fn measure(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    style: &BubbleStyle,
    kind: BubbleKind,
    max_height: Option<f32>,
) -> MeasuredBubble {
    let max_width = safe_nonneg(max_width);
    let pad = style.padding;
    let (text_layout, btn_layout, width, body_height, text_origin, btn_rect) = match kind {
        BubbleKind::Passive | BubbleKind::Interactive => {
            let (reserve, text_max_w) = if kind == BubbleKind::Interactive {
                (CHEVRON_RESERVE, (max_width - CHEVRON_RESERVE).max(16.0))
            } else {
                (0.0, max_width)
            };
            let tl = text::layout(font, font_size, text, text_max_w);
            let (w, bh) = (
                (tl.width + reserve + pad * 2.0).ceil(),
                (tl.height + pad * 2.0).ceil(),
            );
            (tl, None, w, bh, (pad, pad), None)
        }
        BubbleKind::AckRequired => {
            let text_max_w = (max_width - DOT_RESERVE).max(16.0);
            let mut tl = text::layout(font, font_size, text, text_max_w);
            let overhead = ACK_PAD_TOP + ACK_BTN_GAP + ACK_BTN_HEIGHT + ACK_PAD_BOTTOM;
            if let Some(limit) = max_height.filter(|v| v.is_finite())
                && tl.line_height > 0.0
            {
                let max_h = ((limit - style.tail_len).floor() - overhead).max(0.0);
                let max_lines = (max_h / tl.line_height).floor().max(1.0) as usize;
                if tl.height > max_h && tl.lines.len() > max_lines {
                    truncate_layout(&mut tl, font, max_lines, text_max_w);
                }
            }
            let bl = text::layout(font, ACK_BTN_FONT_SIZE, ACK_LABEL, max_width.max(32.0));
            let bw = (bl.width + ACK_BTN_PAD_X)
                .max(ACK_BTN_MIN_WIDTH)
                .min(max_width.max(ACK_BTN_MIN_WIDTH));
            let w = ((tl.width + DOT_RESERVE).max(bw) + pad * 2.0).ceil();
            let bh = (overhead + tl.height).ceil();
            let rect = BubbleRect::new(
                ((w - bw) * 0.5).floor(),
                bh - ACK_PAD_BOTTOM - ACK_BTN_HEIGHT,
                bw,
                ACK_BTN_HEIGHT,
            );
            (
                tl,
                Some(bl),
                w,
                bh,
                (pad + DOT_RESERVE, ACK_PAD_TOP),
                Some(rect),
            )
        }
    };
    let height = (body_height + style.tail_len).ceil();
    MeasuredBubble {
        text_layout,
        btn_layout,
        width,
        body_height,
        height,
        text_origin,
        btn_rect,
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
    let style = sanitize_style(style);
    let mut size = 15.0;
    loop {
        if measure(text, font, size, max_width, &style, kind, None).height <= budget || size <= 11.0
        {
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
    render_with_kind_bounded(text, font, font_size, max_width, scale, style, kind, None)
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
    let style = &sanitize_style(style);
    let m = measure(text, font, font_size, max_width, style, kind, max_height);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubble_kind_parse_and_rect_helpers() {
        assert_eq!(BubbleKind::default(), BubbleKind::Passive);
        for (raw, want) in [
            ("passive", Some(BubbleKind::Passive)),
            ("INTERACTIVE", Some(BubbleKind::Interactive)),
            ("ack", Some(BubbleKind::AckRequired)),
            ("ack-required", Some(BubbleKind::AckRequired)),
            ("ack_required", Some(BubbleKind::AckRequired)),
            ("unknown", None),
        ] {
            assert_eq!(BubbleKind::parse(raw), want, "{raw}");
        }
        let outer = BubbleRect::new(10.0, 20.0, 100.0, 60.0);
        let inner = BubbleRect::new(26.0, 50.0, 68.0, 20.0);
        assert!(outer.contains(50.0, 55.0) && !outer.contains(110.0, 55.0));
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
        let s = BubbleStyle::default();
        let rk = |t, sz, k| render_with_kind(t, &font, sz, 160.0, 1.0, &s, k).unwrap();
        let plain = render("喵~", &font, 15.0, 160.0, 1.0, &s).unwrap();
        let passive = rk("喵~", 15.0, BubbleKind::Passive);
        assert_eq!(plain, passive);
        assert!(passive.actions.is_empty());

        let inter = rk("要不要歇会儿？", 14.0, BubbleKind::Interactive);
        let p2 = render("要不要歇会儿？", &font, 14.0, 160.0, 1.0, &s).unwrap();
        assert_ne!(inter.frame.rgba, p2.frame.rgba);
        assert!(inter.width > p2.width && inter.actions.is_empty());

        let ack = rk("到点吃药啦，记得喝温水", 13.0, BubbleKind::AckRequired);
        assert_eq!(ack.actions.len(), 1);
        assert_eq!(ack.actions[0].action, BubbleAction::Ack);
        assert!(
            BubbleRect::new(0.0, 0.0, ack.width, ack.body_height)
                .contains_rect(ack.actions[0].rect)
        );
        assert!(
            ack.height <= 86.0,
            "短提醒气泡应装进 96px 区：{}",
            ack.height
        );

        // 非有限/负样式与 NaN max_width 归一化；小数 tail_len 向上取整；超长 Ack 封顶。
        let mut bad = s;
        (bad.padding, bad.tail_len, bad.tail_half, bad.line) =
            (f32::NAN, -5.0, f32::INFINITY, -2.0);
        let bad_s = sanitize_style(&bad);
        let mw = measure(
            "喵",
            &font,
            13.0,
            f32::NAN,
            &bad_s,
            BubbleKind::Passive,
            None,
        );
        assert!(mw.width.is_finite() && mw.width >= 0.0 && mw.height == mw.body_height);
        let wb = render("喵", &font, 13.0, 120.0, 1.0, &bad).unwrap();
        assert_eq!(wb.height, wb.body_height);
        let mut frac = s;
        frac.tail_len = 10.3;
        let fb = render("喵", &font, 13.0, 120.0, 1.0, &frac).unwrap();
        assert_eq!(fb.frame.height, (fb.body_height + 10.3).ceil() as u32);
        let long = "记得按时吃药喝温水，".repeat(40);
        let k = BubbleKind::AckRequired;
        let cap =
            render_with_kind_bounded(&long, &font, 11.0, 160.0, 1.0, &s, k, Some(180.0)).unwrap();
        assert!(cap.height <= 180.0 && cap.actions[0].rect.bottom() <= cap.body_height);
    }
}
