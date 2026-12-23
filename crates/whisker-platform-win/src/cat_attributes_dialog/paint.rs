//! 窄长型「猫咪状态」无边框毛玻璃浮卡绘制：统一左右基准线、四段纵向分区与主题令牌驱动（支持现代细条与卡通胶囊两种形态）。

use whisker_platform::cat_attributes::{CatAttributesView, MeterTone};
use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{
        MeterStyle, PanelSurface, StatusCardTokens, Theme, UiRect,
        primitives::{draw_divider_with_color, draw_rounded_fill, draw_rounded_stroke},
    },
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_TOP, DT_VCENTER,
    DT_WORDBREAK,
};

use crate::ui::{
    CompositedLabel, UiFonts, floating_shell::paint_popover_frame_with, scale_dpi, theme,
    widgets::composite_premul_over,
};

use super::layout::{
    AFFECT_KEY, AFFECT_VAL, BODY_KEY, BODY_VAL, CARE_HINT_RECT, CLIENT_W, FOOTER_DIVIDER,
    HEADER_DIVIDER, HEADER_LEFT, HEADER_RIGHT, INNER_W, METER_BAR_H, METER_BAR_OFFSET_Y,
    METER_LABEL_W, METER_ROW_H, METER_START_Y, METER_STRIDE_Y, METERS_DIVIDER, PAD_X,
};

/// 卡通胶囊形态水柱逻辑高度与胶囊内文字水平留白。
const PILL_BAR_H: f32 = 22.0;
const PILL_TEXT_PAD_X: f32 = 10.0;

fn meter_tone_color(tone: MeterTone, tokens: &StatusCardTokens) -> [u8; 4] {
    match tone {
        MeterTone::Good => tokens.meter_good,
        MeterTone::Notice => tokens.meter_notice,
        MeterTone::Warn => tokens.meter_warn,
    }
}

fn meter_value_color(tone: MeterTone, t: &Theme, tokens: &StatusCardTokens) -> [u8; 4] {
    if tokens.meter_style == MeterStyle::PillInside {
        return t.text_primary;
    }
    match tone {
        MeterTone::Good => t.text_secondary,
        MeterTone::Notice => tokens.meter_notice,
        MeterTone::Warn => tokens.meter_warn,
    }
}

fn scaled_rect(r: UiRect, dpi: i32) -> RECT {
    RECT {
        left: scale_dpi(r.x.round() as i32, dpi),
        top: scale_dpi(r.y.round() as i32, dpi),
        right: scale_dpi(r.right().round() as i32, dpi),
        bottom: scale_dpi(r.bottom().round() as i32, dpi),
    }
}

fn overlay_card_chrome(
    frame: &mut Frame,
    view: &CatAttributesView,
    scale: f32,
    tokens: &StatusCardTokens,
) {
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    for div in [HEADER_DIVIDER, METERS_DIVIDER, FOOTER_DIVIDER] {
        draw_divider_with_color(&mut cv, div.x0, div.x1, div.y, tokens.divider);
    }
    let (bar_h, offset_y) = match tokens.meter_style {
        MeterStyle::SlimOutside => (METER_BAR_H, METER_BAR_OFFSET_Y),
        MeterStyle::PillInside => (PILL_BAR_H, 0.0),
    };
    let radius = (bar_h * 0.5).max(1.0);
    for (idx, meter) in view.meters.iter().take(4).enumerate() {
        let y = METER_START_Y + idx as f32 * METER_STRIDE_Y + offset_y;
        let bar = UiRect::new(PAD_X, y, INNER_W, bar_h);
        draw_rounded_fill(&mut cv, bar, radius, tokens.meter_track);
        let pct = meter.percent.min(100);
        if pct > 0 {
            let min_w = if tokens.meter_style == MeterStyle::PillInside {
                bar_h
            } else {
                METER_BAR_H
            };
            let fill_w = (INNER_W * (pct as f32 / 100.0)).clamp(min_w, INNER_W);
            draw_rounded_fill(
                &mut cv,
                UiRect::new(PAD_X, y, fill_w, bar_h),
                radius,
                meter_tone_color(meter.tone, tokens),
            );
        }
        if let Some(border) = tokens.meter_border {
            draw_rounded_stroke(&mut cv, bar, radius, 1.0, border);
        }
    }
    let overlay = cv.into_frame();
    composite_premul_over(frame, &overlay);
}

/// 绘制遵循全局主题预设的窄长毛玻璃状态卡（顶栏心境 + 四条状态条 + 情绪/体态键值行 + 折行提示）。
pub(super) unsafe fn paint_card(
    hwnd: HWND,
    dpi: i32,
    acrylic: bool,
    fonts: &UiFonts,
    view: &CatAttributesView,
) {
    let t = theme::current();
    let tokens = t.status_card_tokens_for(theme::spec().style);
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: &[],
        dividers: &[],
        inputs: &[],
    };

    let mood_pct_text = format!("{}%", view.mood_percent.min(100));
    let body_text = format!("{} · {}", view.body_condition_label, view.body_weight_label);
    let pct_texts: Vec<String> = view
        .meters
        .iter()
        .take(4)
        .map(|m| format!("{}%", m.percent.min(100)))
        .collect();

    let left_flags = (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS).0;
    let right_flags = (DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS).0;
    let wrap_flags = (DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX).0;

    let mut labels: Vec<CompositedLabel<'_>> = Vec::with_capacity(15);

    labels.push(CompositedLabel {
        rect: scaled_rect(HEADER_LEFT, dpi),
        font: fonts.semibold,
        color: t.text_primary,
        text: &view.mood_tone_label,
        flags: left_flags,
    });
    labels.push(CompositedLabel {
        rect: scaled_rect(HEADER_RIGHT, dpi),
        font: fonts.semibold,
        color: t.accent,
        text: &mood_pct_text,
        flags: right_flags,
    });

    for (idx, meter) in view.meters.iter().take(4).enumerate() {
        let y = METER_START_Y + idx as f32 * METER_STRIDE_Y;
        let (left_rc, right_rc) = match tokens.meter_style {
            MeterStyle::SlimOutside => (
                UiRect::new(PAD_X, y, METER_LABEL_W, METER_ROW_H),
                UiRect::new(
                    PAD_X + METER_LABEL_W,
                    y,
                    INNER_W - METER_LABEL_W,
                    METER_ROW_H,
                ),
            ),
            MeterStyle::PillInside => {
                let inner_x = PAD_X + PILL_TEXT_PAD_X;
                let inner_w = INNER_W - PILL_TEXT_PAD_X * 2.0;
                let left_w = 60.0;
                (
                    UiRect::new(inner_x, y, left_w, PILL_BAR_H),
                    UiRect::new(inner_x + left_w, y, inner_w - left_w, PILL_BAR_H),
                )
            }
        };
        labels.push(CompositedLabel {
            rect: scaled_rect(left_rc, dpi),
            font: fonts.caption,
            color: t.text_primary,
            text: &meter.label,
            flags: left_flags,
        });
        labels.push(CompositedLabel {
            rect: scaled_rect(right_rc, dpi),
            font: fonts.section,
            color: meter_value_color(meter.tone, t, &tokens),
            text: &pct_texts[idx],
            flags: right_flags,
        });
    }

    labels.push(CompositedLabel {
        rect: scaled_rect(AFFECT_KEY, dpi),
        font: fonts.caption,
        color: t.text_secondary,
        text: "情绪",
        flags: left_flags,
    });
    labels.push(CompositedLabel {
        rect: scaled_rect(AFFECT_VAL, dpi),
        font: fonts.section,
        color: t.text_primary,
        text: &view.affect_label,
        flags: right_flags,
    });
    labels.push(CompositedLabel {
        rect: scaled_rect(BODY_KEY, dpi),
        font: fonts.caption,
        color: t.text_secondary,
        text: "体态",
        flags: left_flags,
    });
    labels.push(CompositedLabel {
        rect: scaled_rect(BODY_VAL, dpi),
        font: fonts.section,
        color: t.text_primary,
        text: &body_text,
        flags: right_flags,
    });

    labels.push(CompositedLabel {
        rect: scaled_rect(CARE_HINT_RECT, dpi),
        font: fonts.caption,
        color: t.text_secondary,
        text: &view.care_hint,
        flags: wrap_flags,
    });

    unsafe {
        paint_popover_frame_with(
            hwnd,
            dpi,
            CLIENT_W,
            acrylic,
            tokens.acrylic_tint,
            &surface,
            &labels,
            |frame, scale, _| overlay_card_chrome(frame, view, scale, &tokens),
        );
    }
}
