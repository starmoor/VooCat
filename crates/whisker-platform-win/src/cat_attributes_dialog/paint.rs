//! 「猫咪属性面板」自绘双缓冲渲染：分组卡片、语义圆角进度条与 ClearType 文本排版。

use whisker_platform::cat_attributes::{CatAttributesView, MeterTone};
use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{
        Theme, UiRect, colorref,
        primitives::{draw_card, draw_divider, draw_rounded_fill},
    },
};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, HDC, HFONT, HGDIOBJ, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::{
    top_down_bgra_info,
    ui::{UiFonts, dpi_scale, scale_dpi, theme},
};

use super::layout::{
    AFFECT_BAR_H, AFFECT_BAR_Y, AFFECT_COL_GAP, AFFECT_COL_W, AFFECT_LABEL_RECT, AFFECT_TEXT_Y,
    BODY_COL_GAP, BODY_COL_W, BODY_COND_RECT, BODY_HEADER_RECT, BODY_METRIC_BAR_H,
    BODY_METRIC_BAR_Y, BODY_METRIC_TEXT_Y, BODY_WEIGHT_RECT, CARDS, CARE_HINT_RECT, DIVIDERS,
    FOOTER_HINT_RECT, INNER_W, INNER_X, META_RECT, METER_BAR_H, METER_BAR_OFFSET_Y, METER_START_Y,
    METER_STRIDE_Y, MOOD_BAR_RECT, MOOD_LABEL_RECT, MOOD_PCT_RECT, NAME_RECT, PERSONALITY_RECT,
    STATUS_HEADER_RECT, THEME_LABEL_RECT,
};

/// 按当前主题与状态语义返回进度条填充色（无硬编码底色/文字色）。
fn meter_tone_color(tone: MeterTone, t: &Theme) -> [u8; 4] {
    match tone {
        MeterTone::Good => {
            if t.is_dark() {
                [74, 204, 128, 255]
            } else {
                [46, 168, 96, 255]
            }
        }
        MeterTone::Notice => {
            if t.is_dark() {
                [245, 178, 66, 255]
            } else {
                [218, 140, 28, 255]
            }
        }
        MeterTone::Warn => t.destructive,
    }
}

fn affect_channel_color(index: usize, t: &Theme) -> [u8; 4] {
    match index {
        0 => meter_tone_color(MeterTone::Good, t),
        1 => meter_tone_color(MeterTone::Notice, t),
        _ => t.destructive,
    }
}

/// 在矢量画布上绘制单条圆角进度条（底轨 + 按百分比缩放的填充段）。
fn draw_progress_bar(cv: &mut Canvas, rect: UiRect, percent: u8, fill: [u8; 4], t: &Theme) {
    let radius = (rect.h * 0.5).max(1.0);
    draw_rounded_fill(cv, rect, radius, t.seg_track);
    let pct = percent.min(100);
    if pct == 0 {
        return;
    }
    let ratio = pct as f32 / 100.0;
    let fill_w = (rect.w * ratio).max(rect.h).min(rect.w);
    draw_rounded_fill(
        cv,
        UiRect::new(rect.x, rect.y, fill_w, rect.h),
        radius,
        fill,
    );
}

/// 离屏渲染整张面板底图、三张分组卡片、分隔线与全部矢量圆角进度条。
pub(super) fn render_panel_frame(
    pw: u32,
    ph: u32,
    scale: f32,
    t: &Theme,
    view: &CatAttributesView,
) -> Option<Frame> {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let lw = (pw as f32 / s).ceil().max(1.0) as u32;
    let lh = (ph as f32 / s).ceil().max(1.0) as u32;
    let mut cv = Canvas::new(lw, lh, s)?;
    draw_rounded_fill(
        &mut cv,
        UiRect::new(0.0, 0.0, lw as f32, lh as f32),
        0.0,
        t.window_bg,
    );

    for card in &CARDS {
        draw_card(&mut cv, card.rect, t.radius_card, t);
    }
    for div in &DIVIDERS {
        draw_divider(&mut cv, div.x0, div.x1, div.y, t);
    }

    // 卡片 1：长期心境底色条 + 瞬时情绪三通道微型条
    draw_progress_bar(&mut cv, MOOD_BAR_RECT, view.mood_percent, t.accent, t);
    for (idx, ch) in view.affect_channels.iter().enumerate() {
        let x = INNER_X + idx as f32 * (AFFECT_COL_W + AFFECT_COL_GAP);
        let rect = UiRect::new(x, AFFECT_BAR_Y, AFFECT_COL_W, AFFECT_BAR_H);
        draw_progress_bar(&mut cv, rect, ch.percent, affect_channel_color(idx, t), t);
    }

    // 卡片 2：四项公开核心状态条
    for (idx, meter) in view.meters.iter().take(4).enumerate() {
        let y = METER_START_Y + idx as f32 * METER_STRIDE_Y + METER_BAR_OFFSET_Y;
        let rect = UiRect::new(INNER_X, y, INNER_W, METER_BAR_H);
        draw_progress_bar(
            &mut cv,
            rect,
            meter.percent,
            meter_tone_color(meter.tone, t),
            t,
        );
    }

    // 卡片 3：体脂量与肌肉量微型条
    let fat_rect = UiRect::new(INNER_X, BODY_METRIC_BAR_Y, BODY_COL_W, BODY_METRIC_BAR_H);
    let muscle_rect = UiRect::new(
        INNER_X + BODY_COL_W + BODY_COL_GAP,
        BODY_METRIC_BAR_Y,
        BODY_COL_W,
        BODY_METRIC_BAR_H,
    );
    draw_progress_bar(
        &mut cv,
        fat_rect,
        view.body_fat_percent,
        meter_tone_color(MeterTone::Notice, t),
        t,
    );
    draw_progress_bar(&mut cv, muscle_rect, view.muscle_percent, t.accent, t);

    let mut frame = cv.into_frame();
    if frame.width != pw || frame.height != ph {
        frame = crop_frame(&frame, pw, ph);
    }
    Some(frame)
}

fn crop_frame(src: &Frame, pw: u32, ph: u32) -> Frame {
    let mut out = vec![0u8; pw as usize * ph as usize * 4];
    let copy_w = src.width.min(pw) as usize;
    let copy_h = src.height.min(ph) as usize;
    for y in 0..copy_h {
        let s_off = y * src.width as usize * 4;
        let d_off = y * pw as usize * 4;
        out[d_off..d_off + copy_w * 4].copy_from_slice(&src.rgba[s_off..s_off + copy_w * 4]);
    }
    Frame {
        width: pw,
        height: ph,
        rgba: out,
    }
}

unsafe fn draw_text(
    hdc: HDC,
    dpi: i32,
    rect: UiRect,
    font: HFONT,
    color: [u8; 4],
    text: &str,
    right_align: bool,
) {
    if text.is_empty() {
        return;
    }
    let mut rc = RECT {
        left: scale_dpi(rect.x.round() as i32, dpi),
        top: scale_dpi(rect.y.round() as i32, dpi),
        right: scale_dpi(rect.right().round() as i32, dpi),
        bottom: scale_dpi(rect.bottom().round() as i32, dpi),
    };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let align = if right_align { DT_RIGHT } else { DT_LEFT };
    let flags = align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    // SAFETY: `hdc` 与 `font` 在当前 `WM_PAINT` 双缓冲绘制期间有效。
    unsafe {
        let old = SelectObject(hdc, HGDIOBJ(font.0));
        SetTextColor(hdc, COLORREF(colorref(color)));
        let _ = DrawTextW(hdc, &mut wide, &mut rc, flags);
        if !old.is_invalid() {
            SelectObject(hdc, old);
        }
    }
}

unsafe fn draw_all_labels(
    hdc: HDC,
    dpi: i32,
    fonts: &UiFonts,
    t: &Theme,
    view: &CatAttributesView,
) {
    unsafe {
        SetBkMode(hdc, TRANSPARENT);
        draw_text(
            hdc,
            dpi,
            THEME_LABEL_RECT,
            fonts.semibold,
            t.text_primary,
            "界面主题",
            false,
        );

        // 卡片 1：基础资料与双层心情
        draw_text(
            hdc,
            dpi,
            NAME_RECT,
            fonts.semibold,
            t.text_primary,
            &view.name,
            false,
        );
        let meta = format!("{} · {}", view.breed_label, view.age_label);
        draw_text(
            hdc,
            dpi,
            META_RECT,
            fonts.caption,
            t.text_secondary,
            &meta,
            true,
        );
        let personality = format!("性格：{}", view.personality_label);
        draw_text(
            hdc,
            dpi,
            PERSONALITY_RECT,
            fonts.caption,
            t.text_secondary,
            &personality,
            false,
        );

        let mood_lbl = format!("长期心境 · {}", view.mood_tone_label);
        let mood_pct = format!("{}%", view.mood_percent.min(100));
        draw_text(
            hdc,
            dpi,
            MOOD_LABEL_RECT,
            fonts.body,
            t.text_primary,
            &mood_lbl,
            false,
        );
        draw_text(
            hdc,
            dpi,
            MOOD_PCT_RECT,
            fonts.caption,
            t.text_secondary,
            &mood_pct,
            true,
        );

        let affect_lbl = format!("瞬时情绪 · {}", view.affect_label);
        draw_text(
            hdc,
            dpi,
            AFFECT_LABEL_RECT,
            fonts.body,
            t.text_primary,
            &affect_lbl,
            false,
        );
        for (idx, ch) in view.affect_channels.iter().enumerate() {
            let x = INNER_X + idx as f32 * (AFFECT_COL_W + AFFECT_COL_GAP);
            let lbl_rect = UiRect::new(x, AFFECT_TEXT_Y, AFFECT_COL_W * 0.55, 16.0);
            let pct_rect = UiRect::new(
                x + AFFECT_COL_W * 0.45,
                AFFECT_TEXT_Y,
                AFFECT_COL_W * 0.55,
                16.0,
            );
            let pct_str = format!("{}%", ch.percent.min(100));
            draw_text(
                hdc,
                dpi,
                lbl_rect,
                fonts.caption,
                t.text_secondary,
                ch.label,
                false,
            );
            draw_text(
                hdc,
                dpi,
                pct_rect,
                fonts.caption,
                t.text_secondary,
                &pct_str,
                true,
            );
        }

        // 卡片 2：公开状态与轻互动引导
        draw_text(
            hdc,
            dpi,
            STATUS_HEADER_RECT,
            fonts.section,
            t.text_secondary,
            "公开状态",
            false,
        );
        for (idx, meter) in view.meters.iter().take(4).enumerate() {
            let y = METER_START_Y + idx as f32 * METER_STRIDE_Y;
            let left_rc = UiRect::new(INNER_X, y, 160.0, 16.0);
            let right_rc = UiRect::new(INNER_X + 160.0, y, INNER_W - 160.0, 16.0);
            let right_text = format!("{}  {}%", meter.status_text, meter.percent.min(100));
            let tone_col = if meter.tone == MeterTone::Warn {
                t.destructive
            } else {
                t.text_secondary
            };
            draw_text(
                hdc,
                dpi,
                left_rc,
                fonts.body,
                t.text_primary,
                &meter.label,
                false,
            );
            draw_text(
                hdc,
                dpi,
                right_rc,
                fonts.caption,
                tone_col,
                &right_text,
                true,
            );
        }
        draw_text(
            hdc,
            dpi,
            CARE_HINT_RECT,
            fonts.caption,
            t.text_secondary,
            &view.care_hint,
            false,
        );

        // 卡片 3：体态摘要
        draw_text(
            hdc,
            dpi,
            BODY_HEADER_RECT,
            fonts.section,
            t.text_secondary,
            "体态摘要",
            false,
        );
        let cond = format!("体态：{}", view.body_condition_label);
        let weight = format!("体重：{}", view.body_weight_label);
        draw_text(
            hdc,
            dpi,
            BODY_COND_RECT,
            fonts.body,
            t.text_primary,
            &cond,
            false,
        );
        draw_text(
            hdc,
            dpi,
            BODY_WEIGHT_RECT,
            fonts.body,
            t.text_primary,
            &weight,
            true,
        );

        let metrics = [
            ("体脂量", view.body_fat_percent, INNER_X),
            (
                "肌肉量",
                view.muscle_percent,
                INNER_X + BODY_COL_W + BODY_COL_GAP,
            ),
        ];
        for (label, pct, x) in metrics {
            let l_rc = UiRect::new(x, BODY_METRIC_TEXT_Y, BODY_COL_W * 0.55, 16.0);
            let r_rc = UiRect::new(
                x + BODY_COL_W * 0.45,
                BODY_METRIC_TEXT_Y,
                BODY_COL_W * 0.55,
                16.0,
            );
            let p_str = format!("{}%", pct.min(100));
            draw_text(
                hdc,
                dpi,
                l_rc,
                fonts.caption,
                t.text_secondary,
                label,
                false,
            );
            draw_text(
                hdc,
                dpi,
                r_rc,
                fonts.caption,
                t.text_secondary,
                &p_str,
                true,
            );
        }

        // 底部提示
        draw_text(
            hdc,
            dpi,
            FOOTER_HINT_RECT,
            fonts.caption,
            t.text_secondary,
            "主题切换即时生效，关闭面板后自动保存",
            false,
        );
    }
}

/// 在 `WM_PAINT` 中双缓冲绘制整张「猫咪属性面板」（无闪烁，支持热切主题与 Per-Monitor DPI）。
pub(super) unsafe fn paint_dialog(hwnd: HWND, dpi: i32, fonts: &UiFonts, view: &CatAttributesView) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
        let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
        let t = theme::current();
        if let Some(frame) = render_panel_frame(pw, ph, dpi_scale(dpi), t, view) {
            let mem_dc = unsafe { CreateCompatibleDC(Some(hdc)) };
            if !mem_dc.is_invalid() {
                let bmi = top_down_bgra_info(pw as i32, ph as i32);
                let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
                let hbmp = unsafe {
                    CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                        .unwrap_or_default()
                };
                if !hbmp.is_invalid() && !bits.is_null() {
                    let len = pw as usize * ph as usize * 4;
                    // SAFETY: `CreateDIBSection` 分配了 `pw * ph * 4` 字节的 32 位 BGRA 缓冲。
                    let dst = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), len) };
                    frame.copy_as_bgra(dst);
                    let old_bmp = unsafe { SelectObject(mem_dc, HGDIOBJ(hbmp.0)) };
                    unsafe {
                        draw_all_labels(mem_dc, dpi, fonts, t, view);
                        let _ =
                            BitBlt(hdc, 0, 0, pw as i32, ph as i32, Some(mem_dc), 0, 0, SRCCOPY);
                        if !old_bmp.is_invalid() {
                            SelectObject(mem_dc, old_bmp);
                        }
                        let _ = DeleteObject(HGDIOBJ(hbmp.0));
                    }
                }
                unsafe {
                    let _ = DeleteDC(mem_dc);
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}
