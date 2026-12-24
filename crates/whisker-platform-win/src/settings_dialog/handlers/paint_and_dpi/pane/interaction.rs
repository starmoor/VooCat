//! 设置面板右侧滚动子视口内的悬停、移出与左键点击交互（含 Page 5 自绘胶囊、提醒卡片与输入框焦点命中）。

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        card_list::CardHit,
        dpi_scale,
        pill_group::{PillMode, hit_test as pill_hit_test},
        scale_dpi,
    },
};

use super::super::super::super::controls::{
    HEADER_H, INPUT_FRAMES, PAGE_FOCUS_REM, input_frame_for_mode, visible_input_frame,
};
use super::super::super::super::focus_rem::{
    POMO_PILL_SPEC, POMO_PRESET_LABELS, REM_CARD_LIST_SPEC, WEEKDAY_LABELS, WEEKDAY_PILL_SPEC,
    preset_minutes, reminder_slot_to_card,
};
use super::super::super::super::reminders::{
    REM_MODE_DAILY, handle_remove_reminder_at, handle_select_reminder_at,
    handle_toggle_reminder_at, invalidate_rem_card_list, invalidate_weekday_pills,
};
use super::super::super::super::sidebar::SIDEBAR_W;
use super::super::super::super::{ID_POMO_BREAK, ID_POMO_FOCUS, get_ctrl, with_active};
use super::super::invalidate_ui_rect;

enum Page5Click {
    PomoPreset(usize),
    Weekday,
    Card(CardHit),
}

pub(super) unsafe fn handle_pane_hover(pane: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let updates = with_active(|s| {
        if s.active_page != PAGE_FOCUS_REM {
            return None;
        }
        let scale = dpi_scale(s.dpi);
        let lx = px as f32 / scale + SIDEBAR_W as f32;
        let ly = (py + s.scroll.scroll_pos) as f32 / scale + HEADER_H as f32;
        let next_pomo = pill_hit_test(&POMO_PILL_SPEC, POMO_PRESET_LABELS.len(), lx, ly);
        let pomo_c = s.hovered_pomo_pill != next_pomo;
        s.hovered_pomo_pill = next_pomo;

        let next_week = if s.rem_mode == REM_MODE_DAILY {
            pill_hit_test(&WEEKDAY_PILL_SPEC, WEEKDAY_LABELS.len(), lx, ly)
        } else {
            None
        };
        let week_c = s.hovered_weekday_pill != next_week;
        s.hovered_weekday_pill = next_week;

        let items: Vec<_> = s.reminders.iter().map(reminder_slot_to_card).collect();
        let next_card = s
            .rem_card_state
            .hit_test(&REM_CARD_LIST_SPEC, &items, lx, ly);
        let card_c = s.rem_card_state.hovered != next_card;
        s.rem_card_state.hovered = next_card;

        let need_track = s.hovered_pomo_pill.is_some()
            || s.hovered_weekday_pill.is_some()
            || s.rem_card_state.hovered.is_some();
        (pomo_c || week_c || card_c).then_some((s.dpi, need_track, pomo_c, week_c, card_c))
    })
    .flatten();

    if let Some((dpi, need_track, pomo_c, week_c, card_c)) = updates {
        if need_track {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: pane,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        unsafe {
            if pomo_c {
                invalidate_ui_rect(dpi, POMO_PILL_SPEC.rect);
            }
            if week_c {
                invalidate_weekday_pills(HWND::default(), dpi);
            }
            if card_c {
                invalidate_rem_card_list(HWND::default(), dpi);
            }
        }
    }
}

pub(super) unsafe fn handle_pane_leave() {
    let changed = with_active(|s| {
        let pm = s.hovered_pomo_pill.take().is_some();
        let w = s.hovered_weekday_pill.take().is_some();
        let c = s.rem_card_state.hovered.take().is_some();
        (pm || w || c).then_some((s.dpi, pm, w, c))
    })
    .flatten();
    if let Some((dpi, pm, w, c)) = changed {
        unsafe {
            if pm {
                invalidate_ui_rect(dpi, POMO_PILL_SPEC.rect);
            }
            if w {
                invalidate_weekday_pills(HWND::default(), dpi);
            }
            if c {
                invalidate_rem_card_list(HWND::default(), dpi);
            }
        }
    }
}

pub(super) unsafe fn handle_pane_left_click(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let page5_action = with_active(|s| {
        if s.active_page != PAGE_FOCUS_REM {
            return None;
        }
        let scale = dpi_scale(s.dpi);
        let lx = px as f32 / scale + SIDEBAR_W as f32;
        let ly = (py + s.scroll.scroll_pos) as f32 / scale + HEADER_H as f32;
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
                    if let Some(ctrl) = unsafe { get_ctrl(hwnd, ID_POMO_FOCUS) } {
                        let w = to_wide(&focus.to_string());
                        unsafe {
                            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                        }
                    }
                    if let Some(ctrl) = unsafe { get_ctrl(hwnd, ID_POMO_BREAK) } {
                        let w = to_wide(&brk.to_string());
                        unsafe {
                            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                        }
                    }
                    unsafe { super::super::super::super::save::emit_live_patch(hwnd) };
                }
                unsafe { invalidate_ui_rect(dpi, POMO_PILL_SPEC.rect) };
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

    let Some((dpi, active_page, rem_mode, scroll_pos)) =
        with_active(|s| (s.dpi, s.active_page, s.rem_mode, s.scroll.scroll_pos))
    else {
        return;
    };
    let wx = px + scale_dpi(SIDEBAR_W, dpi);
    let wy = py + scroll_pos + scale_dpi(HEADER_H, dpi);
    for &(id, base_r, owner) in &INPUT_FRAMES {
        if !visible_input_frame(id, owner, active_page, rem_mode) {
            continue;
        }
        let r = input_frame_for_mode(id, base_r, rem_mode);
        if wx >= scale_dpi(r.x, dpi)
            && wx < scale_dpi(r.x + r.w, dpi)
            && wy >= scale_dpi(r.y, dpi)
            && wy < scale_dpi(r.y + r.h, dpi)
            && let Some(ctrl) = unsafe { get_ctrl(hwnd, id) }
        {
            unsafe {
                let _ = SetFocus(Some(ctrl));
            }
            break;
        }
    }
}
