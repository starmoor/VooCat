//! 设置面板右侧滚动子视口的离屏 DIB 背景缓存、局部焦点环叠加与 Page 5 自绘胶囊/提醒卡片绘制。
//! 子模块导航：悬停、移出与点击命中交互 `interaction`。

mod interaction;

use whisker_render::{
    canvas::Canvas,
    ui::{
        CardSpec, DividerSpec, InputSpec, PanelSurface, UiRect, colorref, controls::render_panel_bg,
    },
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DrawTextW, EndPaint, HGDIOBJ, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetParent, SendMessageW, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_VSCROLL,
};

use crate::ui::{
    WM_MOUSELEAVE_MSG, blit_frame,
    card_list::{CardListSpec, CardListState, render_card_list},
    dpi_scale,
    pill_group::{PillGroupSpec, PillMode, render_pill_group},
    scale_dpi,
    scroll_pane::{OffscreenBgCache, handle_vscroll, paint_focus_ring_overlay},
    theme,
    widgets::composite_premul_over,
};

use super::super::super::controls::{
    FontHandles, HEADER_H, INPUT_FRAMES, PAGE_FOCUS_REM, input_frame_for_mode, page_cards,
    page_content_height, page_dividers, visible_input_frame,
};
use super::super::super::focus_rem::{
    POMO_PILL_SPEC, POMO_PRESET_LABELS, REM_CARD_LIST_SPEC, WEEKDAY_LABELS, WEEKDAY_PILL_SPEC,
    reminder_slot_to_card,
};
use super::super::super::reminders::REM_MODE_DAILY;
use super::super::super::sidebar::SIDEBAR_W;
use super::super::super::with_active;
use super::handle_mouse_wheel;
use interaction::{handle_pane_hover, handle_pane_leave, handle_pane_left_click};

struct Page5PaintData {
    pomo_preset: usize,
    hovered_pomo: Option<usize>,
    rem_weekdays: Vec<bool>,
    hovered_weekday: Option<usize>,
    cards: Vec<crate::ui::card_list::CardItem>,
    card_state: CardListState,
}

fn hash_pane_key(w: u32, h: u32, dpi: i32, dark: bool, page: usize, rem_mode: usize) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    mix(&mut hash, u64::from(w));
    mix(&mut hash, u64::from(h));
    mix(&mut hash, dpi as u64);
    mix(&mut hash, u64::from(dark));
    mix(&mut hash, page as u64);
    mix(&mut hash, rem_mode as u64);
    hash
}

fn shift_ui_rect(r: UiRect, dx: f32, dy: f32) -> UiRect {
    UiRect::new(r.x + dx, r.y + dy, r.w, r.h)
}

/// 滚动子视口消息回调：缓存静态卡片背景，转发命令/着色给主窗口，处理滚轮与 Page 5 交互。
pub(in crate::settings_dialog) unsafe fn pane_handler(
    pane: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    match msg {
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            unsafe { paint_pane(pane) };
            Some(LRESULT(0))
        }
        WM_DRAWITEM | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN
        | WM_COMMAND => unsafe {
            let parent = GetParent(pane).ok()?;
            Some(SendMessageW(parent, msg, Some(wparam), Some(lparam)))
        },
        WM_VSCROLL => {
            if let Some((dpi, mut scroll)) = with_active(|s| (s.dpi, s.scroll)) {
                unsafe { handle_vscroll(pane, &mut scroll, dpi, wparam) };
                with_active(|s| s.scroll = scroll);
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            let host = unsafe { GetParent(pane) }.unwrap_or(pane);
            if unsafe { handle_mouse_wheel(host, wparam, lparam) } {
                Some(LRESULT(0))
            } else {
                None
            }
        }
        WM_MOUSEMOVE => {
            unsafe { handle_pane_hover(pane, lparam) };
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE_MSG => {
            unsafe { handle_pane_leave() };
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let host = unsafe { GetParent(pane) }.unwrap_or(pane);
            unsafe { handle_pane_left_click(host, lparam) };
            Some(LRESULT(0))
        }
        _ => None,
    }
}

unsafe fn paint_pane(pane: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(pane, &mut ps) };
    if hdc.is_invalid() {
        unsafe {
            let _ = EndPaint(pane, &ps);
        }
        return;
    }
    let ctx = with_active(|s| {
        let page5 = (s.active_page == PAGE_FOCUS_REM).then(|| Page5PaintData {
            pomo_preset: s.pomo_preset,
            hovered_pomo: s.hovered_pomo_pill,
            rem_weekdays: s.rem_weekdays.clone(),
            hovered_weekday: s.hovered_weekday_pill,
            cards: s.reminders.iter().map(reminder_slot_to_card).collect(),
            card_state: s.rem_card_state,
        });
        (
            s.dpi,
            s.active_page,
            s.rem_mode,
            s.focused_id,
            s.scroll.scroll_pos,
            s.pane_cache.as_ref().map(|c| c.key),
            FontHandles {
                body: s.fonts.body,
                semibold: s.fonts.semibold,
                section: s.fonts.section,
                caption: s.fonts.caption,
            },
            page5,
        )
    });
    if let Some((dpi, active_page, rem_mode, focused_id, scroll_pos, cached_key, fonts, page5)) =
        ctx
    {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(pane, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            if pw > 0 && ph > 0 {
                let content_h_px =
                    (scale_dpi(page_content_height(active_page), dpi).max(1) as u32).max(ph);
                let key = hash_pane_key(
                    pw,
                    content_h_px,
                    dpi,
                    theme::is_dark(),
                    active_page,
                    rem_mode,
                );
                let mut fallback_frame = None;
                if cached_key != Some(key)
                    && let Some(frame) =
                        render_static_page(pw, content_h_px, dpi, active_page, rem_mode)
                {
                    if let Some(cache) = unsafe { OffscreenBgCache::from_frame(hdc, key, &frame) } {
                        with_active(|s| s.pane_cache = Some(cache));
                    } else {
                        fallback_frame = Some(frame);
                    }
                }
                if let Some(frame) = fallback_frame {
                    unsafe { blit_frame(hdc, 0, -scroll_pos, &frame) };
                } else {
                    with_active(|s| {
                        if let Some(cache) = s.pane_cache.as_ref()
                            && cache.key == key
                        {
                            unsafe { cache.blit_dirty(hdc, pw, ph, ps.rcPaint, scroll_pos) };
                        }
                    });
                }

                let t = theme::current();
                if focused_id != 0
                    && let Some(&(_, base_r, owner)) =
                        INPUT_FRAMES.iter().find(|&&(fid, _, _)| fid == focused_id)
                    && visible_input_frame(focused_id, owner, active_page, rem_mode)
                {
                    let r = input_frame_for_mode(focused_id, base_r, rem_mode);
                    unsafe {
                        paint_focus_ring_overlay(
                            hdc,
                            dpi,
                            scroll_pos,
                            r.x - SIDEBAR_W,
                            r.y - HEADER_H,
                            r.w,
                            r.h,
                            true,
                            t,
                        );
                    }
                }

                if let Some(data) = page5 {
                    unsafe {
                        overlay_focus_rem_in_pane(
                            hdc, pw, ph, dpi, scroll_pos, t, fonts, rem_mode, &data,
                        );
                    }
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(pane, &ps);
    }
}

fn render_static_page(
    pw: u32,
    content_h_px: u32,
    dpi: i32,
    active_page: usize,
    rem_mode: usize,
) -> Option<whisker_render::frame::Frame> {
    let sx = SIDEBAR_W as f32;
    let sy = HEADER_H as f32;
    let cards: Vec<CardSpec> = page_cards(active_page)
        .iter()
        .map(|c| CardSpec::new(c.rect.x - sx, c.rect.y - sy, c.rect.w, c.rect.h))
        .collect();
    let dividers: Vec<DividerSpec> = page_dividers(active_page)
        .iter()
        .filter(|d| d.y < 580.0)
        .map(|d| DividerSpec {
            x0: d.x0 - sx,
            x1: d.x1 - sx,
            y: d.y - sy,
        })
        .collect();
    let inputs: Vec<InputSpec> = INPUT_FRAMES
        .iter()
        .filter(|&&(id, _, owner)| visible_input_frame(id, owner, active_page, rem_mode))
        .map(|&(id, base_r, _)| {
            let r = input_frame_for_mode(id, base_r, rem_mode);
            InputSpec::new(
                (r.x - SIDEBAR_W) as f32,
                (r.y - HEADER_H) as f32,
                r.w as f32,
                r.h as f32,
                false,
                true,
            )
        })
        .collect();
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: &cards,
        dividers: &dividers,
        inputs: &inputs,
    };
    render_panel_bg(pw, content_h_px, dpi_scale(dpi), t, &surface)
}

#[allow(clippy::too_many_arguments)]
unsafe fn overlay_focus_rem_in_pane(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    pw: u32,
    ph: u32,
    dpi: i32,
    scroll_pos: i32,
    t: &whisker_render::ui::Theme,
    fonts: FontHandles,
    rem_mode: usize,
    data: &Page5PaintData,
) {
    let scale = dpi_scale(dpi);
    let dx = -(SIDEBAR_W as f32);
    let dy = -(HEADER_H as f32) - (scroll_pos as f32 / scale);

    let pomo_spec = PillGroupSpec {
        rect: shift_ui_rect(POMO_PILL_SPEC.rect, dx, dy),
        ..POMO_PILL_SPEC
    };
    let week_spec = PillGroupSpec {
        rect: shift_ui_rect(WEEKDAY_PILL_SPEC.rect, dx, dy),
        ..WEEKDAY_PILL_SPEC
    };
    let list_spec = CardListSpec {
        rect: shift_ui_rect(REM_CARD_LIST_SPEC.rect, dx, dy),
        ..REM_CARD_LIST_SPEC
    };

    let blit_region = |region: UiRect, draw_fn: &mut dyn FnMut(&mut Canvas)| {
        let rx0 = (region.x * scale).floor() as i32 - 2;
        let ry0 = (region.y * scale).floor() as i32 - 2;
        let rx1 = (region.right() * scale).ceil() as i32 + 2;
        let ry1 = (region.bottom() * scale).ceil() as i32 + 2;
        if rx1 <= 0 || ry1 <= 0 || rx0 >= pw as i32 || ry0 >= ph as i32 {
            return;
        }
        let bw = (rx1 - rx0).max(1) as u32;
        let bh = (ry1 - ry0).max(1) as u32;
        let Some(mut bg_frame) = render_panel_bg(
            bw,
            bh,
            scale,
            t,
            &PanelSurface {
                bg: t.card_bg,
                cards: &[],
                dividers: &[],
                inputs: &[],
            },
        ) else {
            return;
        };
        let Some(mut cv) = Canvas::new_pixels(bw, bh, scale) else {
            return;
        };
        draw_fn(&mut cv);
        let overlay = cv.into_frame();
        composite_premul_over(&mut bg_frame, &overlay);
        unsafe { blit_frame(hdc, rx0, ry0, &bg_frame) };
    };

    let mut preset_rects = Vec::new();
    blit_region(pomo_spec.rect, &mut |cv| {
        let off_x = -((pomo_spec.rect.x * scale).floor() - 2.0) / scale;
        let off_y = -((pomo_spec.rect.y * scale).floor() - 2.0) / scale;
        let local = PillGroupSpec {
            rect: shift_ui_rect(pomo_spec.rect, off_x, off_y),
            ..pomo_spec
        };
        let mode = PillMode::Single(data.pomo_preset);
        for mut item in
            render_pill_group(cv, &local, &POMO_PRESET_LABELS, &mode, data.hovered_pomo, t)
        {
            item.rect = shift_ui_rect(item.rect, -off_x, -off_y);
            preset_rects.push(item);
        }
    });

    let mut week_rects = Vec::new();
    if rem_mode == REM_MODE_DAILY {
        blit_region(week_spec.rect, &mut |cv| {
            let off_x = -((week_spec.rect.x * scale).floor() - 2.0) / scale;
            let off_y = -((week_spec.rect.y * scale).floor() - 2.0) / scale;
            let local = PillGroupSpec {
                rect: shift_ui_rect(week_spec.rect, off_x, off_y),
                ..week_spec
            };
            let mode = PillMode::Multi(data.rem_weekdays.clone());
            for mut item in
                render_pill_group(cv, &local, &WEEKDAY_LABELS, &mode, data.hovered_weekday, t)
            {
                item.rect = shift_ui_rect(item.rect, -off_x, -off_y);
                week_rects.push(item);
            }
        });
    }

    let mut row_texts = Vec::new();
    blit_region(list_spec.rect, &mut |cv| {
        let off_x = -((list_spec.rect.x * scale).floor() - 2.0) / scale;
        let off_y = -((list_spec.rect.y * scale).floor() - 2.0) / scale;
        let local = CardListSpec {
            rect: shift_ui_rect(list_spec.rect, off_x, off_y),
            ..list_spec
        };
        for mut row in render_card_list(cv, &local, &data.cards, &data.card_state, t) {
            row.title_rect = shift_ui_rect(row.title_rect, -off_x, -off_y);
            row.subtitle_rect = shift_ui_rect(row.subtitle_rect, -off_x, -off_y);
            if let Some(ar) = row.action_rect {
                row.action_rect = Some(shift_ui_rect(ar, -off_x, -off_y));
            }
            row_texts.push(row);
        }
    });

    unsafe {
        let _ = SetBkMode(hdc, TRANSPARENT);
    }
    let to_rect = |r: UiRect| RECT {
        left: (r.x * scale).round() as i32,
        top: (r.y * scale).round() as i32,
        right: (r.right() * scale).round() as i32,
        bottom: (r.bottom() * scale).round() as i32,
    };
    let draw_text = |r: UiRect, font, fg, text: &str, flags| {
        let mut rc = to_rect(r);
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let old = SelectObject(hdc, HGDIOBJ(font));
            SetTextColor(hdc, COLORREF(colorref(fg)));
            let _ = DrawTextW(hdc, &mut wide, &mut rc, flags);
            if !old.is_invalid() {
                SelectObject(hdc, old);
            }
        }
    };
    let center_flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    let left_flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    for p in preset_rects.into_iter().chain(week_rects) {
        let _ = p.index;
        let fg = if p.selected {
            t.text_on_accent
        } else {
            t.text_primary
        };
        let font = if p.selected {
            fonts.semibold.0
        } else {
            fonts.body.0
        };
        draw_text(p.rect, font, fg, p.label, center_flags);
    }
    if data.cards.is_empty() {
        draw_text(
            list_spec.rect,
            fonts.caption.0,
            t.text_secondary,
            "暂无提醒，可在下方填写内容并点击「添加」",
            center_flags,
        );
    } else {
        for row in row_texts {
            if let Some(item) = data.cards.get(row.index) {
                draw_text(
                    row.title_rect,
                    fonts.body.0,
                    t.text_primary,
                    &item.title,
                    left_flags,
                );
                draw_text(
                    row.subtitle_rect,
                    fonts.caption.0,
                    t.text_secondary,
                    &item.subtitle,
                    left_flags,
                );
                if let (Some(ar), Some(act)) = (row.action_rect, item.action_label.as_deref()) {
                    draw_text(ar, fonts.caption.0, t.destructive, act, center_flags);
                }
            }
        }
    }
}
