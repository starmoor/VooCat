//! 气泡排版：负责样式归一化、文本折行截断、交互档位尺寸测量与自适应字号挑选。

use crate::text::{self, Font};

use super::{BubbleKind, BubbleRect, BubbleStyle};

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
const DUAL_BTN_MIN_WIDTH: f32 = 52.0;
const DUAL_BTN_PAD_X: f32 = 14.0;
const DUAL_BTN_GAP: f32 = 6.0;
const ACK_BTN_GAP: f32 = 5.0;
pub(super) const ACK_PAD_TOP: f32 = 8.0;
const ACK_PAD_BOTTOM: f32 = 7.0;

pub(super) struct MeasuredBubble {
    pub(super) text_layout: text::Layout,
    pub(super) btn_layout: Option<text::Layout>,
    pub(super) snooze_layout: Option<text::Layout>,
    pub(super) width: f32,
    pub(super) body_height: f32,
    pub(super) height: f32,
    pub(super) text_origin: (f32, f32),
    pub(super) btn_rect: Option<BubbleRect>,
    pub(super) snooze_rect: Option<BubbleRect>,
}

fn safe_nonneg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

pub(super) fn sanitize_style(style: &BubbleStyle) -> BubbleStyle {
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

#[allow(clippy::too_many_arguments)]
pub(super) fn measure(
    text: &str,
    font: &Font,
    font_size: f32,
    max_width: f32,
    style: &BubbleStyle,
    kind: BubbleKind,
    snooze_label: Option<&str>,
    max_height: Option<f32>,
) -> MeasuredBubble {
    let max_width = safe_nonneg(max_width);
    let pad = style.padding;
    let snooze_label = snooze_label.map(str::trim).filter(|s| !s.is_empty());
    let (
        text_layout,
        btn_layout,
        snooze_layout,
        width,
        body_height,
        text_origin,
        btn_rect,
        snooze_rect,
    ) = match kind {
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
            (tl, None, None, w, bh, (pad, pad), None, None)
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
            let bh = (overhead + tl.height).ceil();
            let btn_y = bh - ACK_PAD_BOTTOM - ACK_BTN_HEIGHT;
            if let Some(snooze) = snooze_label {
                let sl = text::layout(font, ACK_BTN_FONT_SIZE, snooze, max_width.max(32.0));
                let mut ack_w = (bl.width + DUAL_BTN_PAD_X).max(DUAL_BTN_MIN_WIDTH).ceil();
                let mut snz_w = (sl.width + DUAL_BTN_PAD_X).max(DUAL_BTN_MIN_WIDTH).ceil();
                let cap_w = max_width.max(DUAL_BTN_MIN_WIDTH * 2.0 + DUAL_BTN_GAP);
                if ack_w + DUAL_BTN_GAP + snz_w > cap_w {
                    let avail = (cap_w - DUAL_BTN_GAP).max(2.0);
                    let ratio = avail / (ack_w + snz_w);
                    ack_w = (ack_w * ratio).floor().max(1.0);
                    snz_w = (avail - ack_w).floor().max(1.0);
                }
                let row_w = ack_w + DUAL_BTN_GAP + snz_w;
                let w = ((tl.width + DOT_RESERVE).max(row_w) + pad * 2.0).ceil();
                let start_x = ((w - row_w) * 0.5).floor();
                let ack_rect = BubbleRect::new(start_x, btn_y, ack_w, ACK_BTN_HEIGHT);
                let snz_rect = BubbleRect::new(
                    ack_rect.right() + DUAL_BTN_GAP,
                    btn_y,
                    snz_w,
                    ACK_BTN_HEIGHT,
                );
                (
                    tl,
                    Some(bl),
                    Some(sl),
                    w,
                    bh,
                    (pad + DOT_RESERVE, ACK_PAD_TOP),
                    Some(ack_rect),
                    Some(snz_rect),
                )
            } else {
                let bw = (bl.width + ACK_BTN_PAD_X)
                    .max(ACK_BTN_MIN_WIDTH)
                    .min(max_width.max(ACK_BTN_MIN_WIDTH));
                let w = ((tl.width + DOT_RESERVE).max(bw) + pad * 2.0).ceil();
                let rect = BubbleRect::new(((w - bw) * 0.5).floor(), btn_y, bw, ACK_BTN_HEIGHT);
                (
                    tl,
                    Some(bl),
                    None,
                    w,
                    bh,
                    (pad + DOT_RESERVE, ACK_PAD_TOP),
                    Some(rect),
                    None,
                )
            }
        }
    };
    let height = (body_height + style.tail_len).ceil();
    MeasuredBubble {
        text_layout,
        btn_layout,
        snooze_layout,
        width,
        body_height,
        height,
        text_origin,
        btn_rect,
        snooze_rect,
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
        if measure(text, font, size, max_width, &style, kind, None, None).height <= budget
            || size <= 11.0
        {
            return size;
        }
        size -= 1.0;
    }
}
