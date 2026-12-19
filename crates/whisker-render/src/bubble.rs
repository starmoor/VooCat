//! 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。
//!
//! 子模块导航：文本折行与尺寸排版 `layout`，矢量绘制与按钮渲染 `paint`。

mod layout;
mod paint;
#[cfg(test)]
mod tests;

use std::io;

use tiny_skia::Color;

use crate::{frame::Frame, text::Font};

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

/// 气泡微边框皮肤（ID-70）。默认为纯白云朵气泡，与既有像素严格一致。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BubbleSkin {
    /// 默认纯白云朵气泡（与既有渲染 0-diff）。
    #[default]
    Default,
    /// 暖杏纸感便签皮肤：米杏底色、暖棕细边与左上角极克制折角/胶带微细节。
    WarmNote,
    /// 星夜微光皮肤：深靛蓝柔和底色、星尘银白文字与右上角微淡星芒点缀。
    Starlight,
}

impl BubbleSkin {
    /// 稳定字符串标识（供 CLI 与配置使用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::WarmNote => "warm-note",
            Self::Starlight => "starlight",
        }
    }
}

/// 解析气泡皮肤名称（忽略前后空白与大小写，兼容连字符与下划线）。
pub fn parse_bubble_skin(raw: &str) -> Option<BubbleSkin> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "default" | "cloud" => Some(BubbleSkin::Default),
        "warm-note" | "warm_note" | "warmnote" | "note" => Some(BubbleSkin::WarmNote),
        "starlight" | "star" | "night" => Some(BubbleSkin::Starlight),
        _ => None,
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
    render_speech_bounded_with_skin(
        msg,
        font,
        font_size,
        max_width,
        scale,
        style,
        max_height,
        BubbleSkin::Default,
    )
}

/// 按指定皮肤渲染气泡（`BubbleSkin::Default` 与既有 `render_speech` 严格 0-diff）。
#[allow(clippy::too_many_arguments)]
pub fn render_speech_with_skin(
    msg: SpeechBubble<'_>,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
    skin: BubbleSkin,
) -> io::Result<Bubble> {
    render_speech_bounded_with_skin(msg, font, font_size, max_width, scale, style, None, skin)
}

/// 按指定皮肤与可选高度上限渲染气泡。
#[allow(clippy::too_many_arguments)]
pub fn render_speech_bounded_with_skin(
    msg: SpeechBubble<'_>,
    font: &Font,
    font_size: f32,
    max_width: f32,
    scale: f32,
    style: &BubbleStyle,
    max_height: Option<f32>,
    skin: BubbleSkin,
) -> io::Result<Bubble> {
    paint::paint_bubble_with_skin(
        msg, font, font_size, max_width, scale, style, max_height, skin,
    )
}
