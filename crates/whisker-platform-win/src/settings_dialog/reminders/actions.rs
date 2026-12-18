//! 设置面板「定时提醒」卡片的添加、删除、启停与清理已完成按钮响应处理。

use std::time::{SystemTime, UNIX_EPOCH};

use whisker_core::time::UnixMs;
use whisker_platform::settings::{format_reminder_new_row, format_reminder_view_row};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetDlgItem, SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{timezone::local_offset_secs, to_wide, ui::segmented};

use super::super::{
    ID_REM_AT, ID_REM_DAYS, ID_REM_EVERY, ID_REM_LIST, ID_REM_MODE, ID_REM_TEXT, ID_REM_WINDOW,
    LB_ADDSTRING_MSG, LB_DELETESTRING_MSG, LB_GETCURSEL_MSG, LB_INSERTSTRING_MSG, LB_SETCURSEL_MSG,
    ReminderSlot, read_text, with_active,
};
use super::{
    REM_MODE_DAILY, REM_MODE_INTERVAL, REM_MODE_ONCE, clear_rem_hint, set_rem_hint,
    validate_new_reminder,
};

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(in crate::settings_dialog) unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    let mode = unsafe { GetDlgItem(Some(hwnd), ID_REM_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(REM_MODE_INTERVAL);
    let (at_raw, days_raw, every_raw, window_raw) = if mode == REM_MODE_INTERVAL {
        (
            String::new(),
            String::new(),
            unsafe { read_text(hwnd, ID_REM_EVERY) },
            unsafe { read_text(hwnd, ID_REM_WINDOW) },
        )
    } else if mode == REM_MODE_DAILY {
        (
            unsafe { read_text(hwnd, ID_REM_AT) },
            unsafe { read_text(hwnd, ID_REM_DAYS) },
            String::new(),
            String::new(),
        )
    } else {
        (
            unsafe { read_text(hwnd, ID_REM_AT) },
            String::new(),
            String::new(),
            String::new(),
        )
    };
    let (now_ms, offset) = if mode == REM_MODE_ONCE {
        let ms = current_unix_ms();
        (ms, local_offset_secs(UnixMs(ms)))
    } else {
        (0, 0)
    };
    let rem = match validate_new_reminder(
        mode,
        &text,
        &at_raw,
        &days_raw,
        &every_raw,
        &window_raw,
        now_ms,
        offset,
    ) {
        Ok(rem) => rem,
        Err(msg) => {
            unsafe { set_rem_hint(hwnd, msg, true) };
            return;
        }
    };
    unsafe { clear_rem_hint(hwnd) };

    let display = format_reminder_new_row(&rem);
    if let Ok(list) = unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) } {
        let w = to_wide(&display);
        unsafe {
            SendMessageW(
                list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    let empty = to_wide("");
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_TEXT) } {
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    if mode != REM_MODE_INTERVAL
        && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_AT) }
    {
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    if mode == REM_MODE_DAILY
        && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_DAYS) }
    {
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    with_active(|state| {
        state.reminders.push(ReminderSlot::Added(rem));
    });
}

pub(in crate::settings_dialog) unsafe fn handle_remove_reminder(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = with_active(|state| {
        if idx < state.reminders.len() {
            if let ReminderSlot::Existing(view) = state.reminders.remove(idx) {
                if !state.remove_reminder_ids.iter().any(|id| id == &view.id) {
                    state.remove_reminder_ids.push(view.id.clone());
                }
                state.set_reminder_enabled.retain(|(id, _)| id != &view.id);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
            clear_rem_hint(hwnd);
        }
    }
}

enum ToggleOutcome {
    Updated(String),
    Done,
    Unsaved,
    None,
}

/// 切换选中已有未完成提醒的启停状态并即时刷新列表行文案（点保存落盘）。
pub(in crate::settings_dialog) unsafe fn handle_toggle_reminder(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let outcome = with_active(|state| match state.reminders.get_mut(idx) {
        Some(ReminderSlot::Existing(view)) if view.done => ToggleOutcome::Done,
        Some(ReminderSlot::Existing(view)) => {
            view.enabled = !view.enabled;
            if let Some(entry) = state
                .set_reminder_enabled
                .iter_mut()
                .find(|(id, _)| id == &view.id)
            {
                entry.1 = view.enabled;
            } else {
                state
                    .set_reminder_enabled
                    .push((view.id.clone(), view.enabled));
            }
            ToggleOutcome::Updated(format_reminder_view_row(view))
        }
        Some(ReminderSlot::Added(_)) => ToggleOutcome::Unsaved,
        None => ToggleOutcome::None,
    })
    .unwrap_or(ToggleOutcome::None);
    match outcome {
        ToggleOutcome::Updated(line) => {
            let w = to_wide(&line);
            unsafe {
                SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
                SendMessageW(
                    list,
                    LB_INSERTSTRING_MSG,
                    Some(WPARAM(idx)),
                    Some(LPARAM(w.as_ptr() as isize)),
                );
                SendMessageW(list, LB_SETCURSEL_MSG, Some(WPARAM(idx)), None);
                clear_rem_hint(hwnd);
            }
        }
        ToggleOutcome::Done => unsafe {
            set_rem_hint(hwnd, "已完成提醒无需启停", false);
        },
        ToggleOutcome::Unsaved => unsafe {
            set_rem_hint(hwnd, "新增提醒请先点保存后再启停", false);
        },
        ToggleOutcome::None => {}
    }
}

/// 从列表中移除全部已完成已有提醒并标记待保存清理。
pub(in crate::settings_dialog) unsafe fn handle_prune_done_reminders(hwnd: HWND) {
    let done_indices = with_active(|state| {
        let mut indices = Vec::new();
        let mut ids = Vec::new();
        for (idx, slot) in state.reminders.iter().enumerate() {
            if let ReminderSlot::Existing(view) = slot
                && view.done
            {
                indices.push(idx);
                ids.push(view.id.clone());
            }
        }
        if indices.is_empty() {
            return Vec::new();
        }
        for &idx in indices.iter().rev() {
            state.reminders.remove(idx);
        }
        state.remove_reminder_ids.retain(|id| !ids.contains(id));
        state
            .set_reminder_enabled
            .retain(|(id, _)| !ids.contains(id));
        state.prune_done_reminders = true;
        indices
    })
    .unwrap_or_default();
    if done_indices.is_empty() {
        unsafe {
            set_rem_hint(hwnd, "当前没有已完成提醒", false);
        }
        return;
    }
    if let Ok(list) = unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) } {
        for &idx in done_indices.iter().rev() {
            unsafe {
                SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
            }
        }
    }
    let msg = format!("已移除 {} 条已完成（点保存生效）", done_indices.len());
    unsafe {
        set_rem_hint(hwnd, &msg, false);
    }
}
