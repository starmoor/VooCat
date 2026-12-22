//! 设置面板的自绘背景（含左侧导航边栏）、第 6 页实时自绘胶囊/卡片列表、焦点环更新、点击/滚轮与 `WM_DPICHANGED` 重排逻辑。

use whisker_render::{
    canvas::Canvas,
    ui::{PanelSurface, UiRect, colorref, controls::render_panel_bg},
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DrawTextW, EndPaint, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetDlgItem, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, SetWindowTextW,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        UiFonts,
        card_list::{CardHit, CardListState, render_card_list},
        dpi_scale, invalidate_logical, outer_size_for_client,
        pill_group::{PillMode, hit_test as pill_hit_test, render_pill_group},
        scale_dpi, theme,
        widgets::composite_premul_over,
    },
};

use super::super::controls::{
    FontHandles, INPUT_FRAMES, PAGE_FOCUS_REM, apply_layout, input_frame_for_mode, page_cards,
    page_dividers, sync_page_visibility, visible_input_frame,
};
use super::super::focus_rem::{
    POMO_PILL_SPEC, POMO_PRESET_LABELS, REM_CARD_LIST_SPEC, WEEKDAY_LABELS, WEEKDAY_PILL_SPEC,
    preset_minutes, reminder_slot_to_card,
};
use super::super::reminders::{
    REM_MODE_DAILY, handle_remove_reminder_at, handle_select_reminder_at,
    handle_toggle_reminder_at, invalidate_rem_card_list, invalidate_weekday_pills,
};
use super::super::sidebar::{SIDEBAR_W, hit_test, paint_frame_and_sidebar};
use super::super::{
    CLIENT_H, CLIENT_W, ID_POMO_BREAK, ID_POMO_FOCUS, WIN_EX_STYLE, WIN_STYLE, with_active,
};

struct Page5PaintData {
    pomo_preset: usize,
    hovered_pomo: Option<usize>,
    rem_weekdays: Vec<bool>,
    hovered_weekday: Option<usize>,
    cards: Vec<crate::ui::card_list::CardItem>,
    card_state: CardListState,
}

pub(super) unsafe fn paint_dialog(hwnd: HWND) {
    let Some((dpi, active_page, hovered_page, focused_id, rem_mode, fonts, acrylic, page5)) =
        with_active(|s| {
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
                s.hovered_page,
                s.focused_id,
                s.rem_mode,
                FontHandles {
                    body: s.fonts.body,
                    semibold: s.fonts.semibold,
                    section: s.fonts.section,
                    caption: s.fonts.caption,
                },
                s.acrylic_enabled,
                page5,
            )
        })
    else {
        return;
    };
    let inputs: Vec<_> = INPUT_FRAMES
        .iter()
        .filter(|&&(id, _, owner)| visible_input_frame(id, owner, active_page, rem_mode))
        .map(|&(id, r, _)| input_frame_for_mode(id, r, rem_mode).to_input(focused_id == id))
        .collect();
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: page_cards(active_page),
        dividers: page_dividers(active_page),
        inputs: &inputs,
    };
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let (pw, ph) = (
            rc.right.saturating_sub(rc.left).max(0) as u32,
            rc.bottom.saturating_sub(rc.top).max(0) as u32,
        );
        if let Some(mut frame) = render_panel_bg(pw, ph, dpi_scale(dpi), t, &surface) {
            if let Some(data) = page5 {
                unsafe {
                    overlay_focus_rem_controls(
                        hdc,
                        hwnd,
                        &mut frame,
                        dpi,
                        t,
                        active_page,
                        hovered_page,
                        acrylic,
                        fonts,
                        rem_mode,
                        &data,
                    );
                }
            } else {
                unsafe {
                    paint_frame_and_sidebar(
                        hdc,
                        hwnd,
                        &mut frame,
                        dpi,
                        t,
                        active_page,
                        hovered_page,
                        acrylic,
                        fonts,
                    );
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

/// 在第 6 页「专注与提醒」渲染实时番茄钟预设胶囊组、提醒卡片列表与（每天模式）星期多选胶囊。
#[allow(clippy::too_many_arguments)]
unsafe fn overlay_focus_rem_controls(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    hwnd: HWND,
    frame: &mut whisker_render::frame::Frame,
    dpi: i32,
    t: &whisker_render::ui::Theme,
    active_page: usize,
    hovered_page: Option<usize>,
    acrylic: bool,
    fonts: FontHandles,
    rem_mode: usize,
    data: &Page5PaintData,
) {
    let scale = dpi_scale(dpi);
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    let pomo_mode = PillMode::Single(data.pomo_preset);
    let preset_rects = render_pill_group(
        &mut cv,
        &POMO_PILL_SPEC,
        &POMO_PRESET_LABELS,
        &pomo_mode,
        data.hovered_pomo,
        t,
    );
    let week_rects = if rem_mode == REM_MODE_DAILY {
        let week_mode = PillMode::Multi(data.rem_weekdays.clone());
        render_pill_group(
            &mut cv,
            &WEEKDAY_PILL_SPEC,
            &WEEKDAY_LABELS,
            &week_mode,
            data.hovered_weekday,
            t,
        )
    } else {
        Vec::new()
    };
    let row_texts = render_card_list(
        &mut cv,
        &REM_CARD_LIST_SPEC,
        &data.cards,
        &data.card_state,
        t,
    );

    let overlay = cv.into_frame();
    composite_premul_over(frame, &overlay);

    unsafe {
        paint_frame_and_sidebar(
            hdc,
            hwnd,
            frame,
            dpi,
            t,
            active_page,
            hovered_page,
            acrylic,
            fonts,
        );
        let _ = SetBkMode(hdc, TRANSPARENT);
    }
    let to_rect = |r: UiRect| RECT {
        left: scale_dpi(r.x.round() as i32, dpi),
        top: scale_dpi(r.y.round() as i32, dpi),
        right: scale_dpi(r.right().round() as i32, dpi),
        bottom: scale_dpi(r.bottom().round() as i32, dpi),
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
            REM_CARD_LIST_SPEC.rect,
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

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        section: next_fonts.section,
        caption: next_fonts.caption,
    };
    let Some((old_fonts, rem_mode)) = with_active(|s| {
        s.dpi = new_dpi;
        (std::mem::replace(&mut s.fonts, next_fonts), s.rem_mode)
    }) else {
        return;
    };
    // SAFETY: 新字体已存入 `DialogState`，所有子控件切换完成后再释放 `old_fonts`。
    unsafe { apply_layout(hwnd, new_dpi, handles, rem_mode) };
    drop(old_fonts);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let acrylic = theme::apply_sidebar_acrylic(hwnd, scale_dpi(SIDEBAR_W, new_dpi));
        with_active(|s| s.acrylic_enabled = acrylic);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let changed = with_active(|s| {
        let prev = s.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        s.focused_id = next;
        (prev != next).then_some((s.dpi, s.active_page, s.rem_mode, prev, next))
    })
    .flatten();
    if let Some((dpi, active_page, rem_mode, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(&(_, base_r, owner)) =
                INPUT_FRAMES.iter().find(|&&(fid, _, _)| fid == target)
                && visible_input_frame(target, owner, active_page, rem_mode)
            {
                let r = input_frame_for_mode(target, base_r, rem_mode);
                unsafe { invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8) };
            }
        }
    }
}

unsafe fn invalidate_ui_rect(hwnd: HWND, dpi: i32, r: UiRect) {
    unsafe {
        invalidate_logical(
            hwnd,
            dpi,
            r.x.floor() as i32 - 2,
            r.y.floor() as i32 - 2,
            r.w.ceil() as i32 + 4,
            r.h.ceil() as i32 + 4,
        );
    }
}

pub(super) unsafe fn handle_sidebar_hover(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let updates = with_active(|s| {
        let scale = dpi_scale(s.dpi);
        let (lx, ly) = (px as f32 / scale, py as f32 / scale);
        let next_page = hit_test(px, py, s.dpi);
        let page_changed = s.hovered_page != next_page;
        s.hovered_page = next_page;

        let mut pomo_changed = false;
        let mut week_changed = false;
        let mut card_changed = false;
        if s.active_page == PAGE_FOCUS_REM {
            let next_pomo = pill_hit_test(&POMO_PILL_SPEC, POMO_PRESET_LABELS.len(), lx, ly);
            pomo_changed = s.hovered_pomo_pill != next_pomo;
            s.hovered_pomo_pill = next_pomo;

            let next_week = if s.rem_mode == REM_MODE_DAILY {
                pill_hit_test(&WEEKDAY_PILL_SPEC, WEEKDAY_LABELS.len(), lx, ly)
            } else {
                None
            };
            week_changed = s.hovered_weekday_pill != next_week;
            s.hovered_weekday_pill = next_week;

            let items: Vec<_> = s.reminders.iter().map(reminder_slot_to_card).collect();
            let next_card = s
                .rem_card_state
                .hit_test(&REM_CARD_LIST_SPEC, &items, lx, ly);
            card_changed = s.rem_card_state.hovered != next_card;
            s.rem_card_state.hovered = next_card;
        }
        let need_track = s.hovered_page.is_some()
            || s.hovered_pomo_pill.is_some()
            || s.hovered_weekday_pill.is_some()
            || s.rem_card_state.hovered.is_some();
        (page_changed || pomo_changed || week_changed || card_changed).then_some((
            s.dpi,
            need_track,
            page_changed,
            pomo_changed,
            week_changed,
            card_changed,
        ))
    })
    .flatten();

    if let Some((dpi, need_track, page_c, pomo_c, week_c, card_c)) = updates {
        if need_track {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        unsafe {
            if page_c {
                invalidate_logical(hwnd, dpi, 0, 0, SIDEBAR_W, CLIENT_H);
            }
            if pomo_c {
                invalidate_ui_rect(hwnd, dpi, POMO_PILL_SPEC.rect);
            }
            if week_c {
                invalidate_weekday_pills(hwnd, dpi);
            }
            if card_c {
                invalidate_rem_card_list(hwnd, dpi);
            }
        }
    }
}

pub(super) unsafe fn handle_sidebar_leave(hwnd: HWND) {
    let changed = with_active(|s| {
        let p = s.hovered_page.take().is_some();
        let pm = s.hovered_pomo_pill.take().is_some();
        let w = s.hovered_weekday_pill.take().is_some();
        let c = s.rem_card_state.hovered.take().is_some();
        (p || pm || w || c).then_some((s.dpi, p, pm, w, c))
    })
    .flatten();
    if let Some((dpi, p, pm, w, c)) = changed {
        unsafe {
            if p {
                invalidate_logical(hwnd, dpi, 0, 0, SIDEBAR_W, CLIENT_H);
            }
            if pm {
                invalidate_ui_rect(hwnd, dpi, POMO_PILL_SPEC.rect);
            }
            if w {
                invalidate_weekday_pills(hwnd, dpi);
            }
            if c {
                invalidate_rem_card_list(hwnd, dpi);
            }
        }
    }
}

pub(super) unsafe fn handle_mouse_wheel(hwnd: HWND, wparam: WPARAM) {
    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let changed = with_active(|s| {
        if s.active_page != PAGE_FOCUS_REM {
            return None;
        }
        let prev = s.rem_card_state.scroll_y;
        s.rem_card_state.scroll_y -= delta * 0.25;
        s.rem_card_state
            .clamp_scroll(&REM_CARD_LIST_SPEC, s.reminders.len());
        ((s.rem_card_state.scroll_y - prev).abs() > 0.1).then_some(s.dpi)
    })
    .flatten();
    if let Some(dpi) = changed {
        unsafe { invalidate_rem_card_list(hwnd, dpi) };
    }
}

pub(super) unsafe fn handle_left_click(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let switch = with_active(|s| {
        let target = hit_test(px, py, s.dpi)?;
        if target != s.active_page {
            s.active_page = target;
            s.focused_id = 0;
            Some((target, s.rem_mode))
        } else {
            None
        }
    })
    .flatten();
    if let Some((page, rem_mode)) = switch {
        unsafe { sync_page_visibility(hwnd, page, rem_mode) };
        return;
    }

    // 第 6 页自绘胶囊组与卡片列表点击处理
    let page5_action = with_active(|s| {
        if s.active_page != PAGE_FOCUS_REM {
            return None;
        }
        let scale = dpi_scale(s.dpi);
        let (lx, ly) = (px as f32 / scale, py as f32 / scale);
        if let Some(idx) = pill_hit_test(&POMO_PILL_SPEC, POMO_PRESET_LABELS.len(), lx, ly) {
            let mut mode = PillMode::Single(s.pomo_preset);
            if mode.toggle(idx)
                && let PillMode::Single(next) = mode
            {
                s.pomo_preset = next;
            }
            return Some((s.dpi, Page5Click::PomoPreset(s.pomo_preset)));
        }
        if s.rem_mode == REM_MODE_DAILY
            && let Some(idx) = pill_hit_test(&WEEKDAY_PILL_SPEC, WEEKDAY_LABELS.len(), lx, ly)
        {
            let mut mode = PillMode::Multi(std::mem::take(&mut s.rem_weekdays));
            let _ = mode.toggle(idx);
            if let PillMode::Multi(next) = mode {
                s.rem_weekdays = next;
            }
            return Some((s.dpi, Page5Click::Weekday));
        }
        let items: Vec<_> = s.reminders.iter().map(reminder_slot_to_card).collect();
        if let Some(hit) = s
            .rem_card_state
            .hit_test(&REM_CARD_LIST_SPEC, &items, lx, ly)
        {
            return Some((s.dpi, Page5Click::Card(hit)));
        }
        None
    })
    .flatten();
    if let Some((dpi, action)) = page5_action {
        match action {
            Page5Click::PomoPreset(idx) => {
                if let Some((focus, brk)) = preset_minutes(idx) {
                    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_POMO_FOCUS) } {
                        let w = to_wide(&focus.to_string());
                        unsafe {
                            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                        }
                    }
                    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_POMO_BREAK) } {
                        let w = to_wide(&brk.to_string());
                        unsafe {
                            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                        }
                    }
                }
                unsafe { invalidate_ui_rect(hwnd, dpi, POMO_PILL_SPEC.rect) };
            }
            Page5Click::Weekday => unsafe {
                invalidate_weekday_pills(hwnd, dpi);
            },
            Page5Click::Card(CardHit::Body(idx)) => unsafe {
                handle_select_reminder_at(hwnd, idx);
            },
            Page5Click::Card(CardHit::Toggle(idx)) => unsafe {
                handle_toggle_reminder_at(hwnd, idx);
            },
            Page5Click::Card(CardHit::Action(idx)) => unsafe {
                handle_remove_reminder_at(hwnd, idx);
            },
        }
        return;
    }

    let Some((dpi, active_page, rem_mode)) = with_active(|s| (s.dpi, s.active_page, s.rem_mode))
    else {
        return;
    };
    for &(id, base_r, owner) in &INPUT_FRAMES {
        if !visible_input_frame(id, owner, active_page, rem_mode) {
            continue;
        }
        let r = input_frame_for_mode(id, base_r, rem_mode);
        if px >= scale_dpi(r.x, dpi)
            && px < scale_dpi(r.x + r.w, dpi)
            && py >= scale_dpi(r.y, dpi)
            && py < scale_dpi(r.y + r.h, dpi)
            && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) }
        {
            unsafe {
                let _ = SetFocus(Some(ctrl));
            }
            break;
        }
    }
}

enum Page5Click {
    PomoPreset(usize),
    Weekday,
    Card(CardHit),
}
