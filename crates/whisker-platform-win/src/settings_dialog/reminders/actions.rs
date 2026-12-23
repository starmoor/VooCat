//! 设置面板「定时提醒」卡片的添加/更新、删除、行内启停、回填编辑与清理已完成按钮响应处理。

use std::time::{SystemTime, UNIX_EPOCH};

use whisker_core::time::UnixMs;
use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{timezone::local_offset_secs, to_wide, ui::segmented};

use super::super::focus_rem::{REM_CARD_LIST_SPEC, extract_slot_editor, flags_to_days_expr};
use super::super::{
    CB_SETCURSEL_MSG, ID_REM_ADD, ID_REM_AT, ID_REM_EVERY, ID_REM_MODE, ID_REM_TEXT, ID_REM_WINDOW,
    ReminderSlot, read_text, with_active,
};
use super::{
    REM_MODE_DAILY, REM_MODE_INTERVAL, REM_MODE_ONCE, clear_rem_hint, invalidate_rem_card_list,
    invalidate_weekday_pills, set_rem_hint, sync_mode_ui, validate_new_reminder,
};

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

unsafe fn set_ctrl_text(hwnd: HWND, id: i32, text: &str) {
    if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, id) } {
        let w = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
        }
    }
}

unsafe fn reset_add_button_label(hwnd: HWND, editing: bool) {
    let label = if editing { "更新" } else { "添加" };
    unsafe { set_ctrl_text(hwnd, ID_REM_ADD, label) };
}

pub(in crate::settings_dialog) unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    let mode = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_REM_MODE) }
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
        let days_expr = with_active(|s| flags_to_days_expr(&s.rem_weekdays))
            .unwrap_or_else(|| "每天".to_string());
        (
            unsafe { read_text(hwnd, ID_REM_AT) },
            days_expr,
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

    let (dpi, was_update) = with_active(|state| {
        let updated = if let Some(idx) = state.editing_rem_idx.take()
            && idx < state.reminders.len()
        {
            let old = std::mem::replace(&mut state.reminders[idx], ReminderSlot::Added(rem));
            if let ReminderSlot::Existing(view) = old {
                if !state.remove_reminder_ids.iter().any(|id| id == &view.id) {
                    state.remove_reminder_ids.push(view.id.clone());
                }
                state.set_reminder_enabled.retain(|(id, _)| id != &view.id);
            }
            state.rem_card_state.selected = None;
            true
        } else {
            state.reminders.push(ReminderSlot::Added(rem));
            false
        };
        state
            .rem_card_state
            .clamp_scroll(&REM_CARD_LIST_SPEC, state.reminders.len());
        (state.dpi, updated)
    })
    .unwrap_or((96, false));

    unsafe {
        set_ctrl_text(hwnd, ID_REM_TEXT, "");
        if mode != REM_MODE_INTERVAL {
            set_ctrl_text(hwnd, ID_REM_AT, "");
        }
        reset_add_button_label(hwnd, false);
        if was_update {
            set_rem_hint(hwnd, "已更新提醒（点保存生效）", false);
        } else {
            clear_rem_hint(hwnd);
        }
        invalidate_rem_card_list(hwnd, dpi);
    }
}

/// 删除自绘卡片列表指定索引的提醒并同步编辑状态。
pub(in crate::settings_dialog) unsafe fn handle_remove_reminder_at(hwnd: HWND, idx: usize) {
    let result = with_active(|state| {
        if idx >= state.reminders.len() {
            return None;
        }
        if let ReminderSlot::Existing(view) = state.reminders.remove(idx) {
            if !state.remove_reminder_ids.iter().any(|id| id == &view.id) {
                state.remove_reminder_ids.push(view.id.clone());
            }
            state.set_reminder_enabled.retain(|(id, _)| id != &view.id);
        }
        let mut reset_editor = false;
        if let Some(ed) = state.editing_rem_idx {
            if ed == idx {
                state.editing_rem_idx = None;
                state.rem_card_state.selected = None;
                reset_editor = true;
            } else if ed > idx {
                state.editing_rem_idx = Some(ed - 1);
                state.rem_card_state.selected = Some(ed - 1);
            }
        }
        state.rem_card_state.hovered = None;
        state
            .rem_card_state
            .clamp_scroll(&REM_CARD_LIST_SPEC, state.reminders.len());
        Some((state.dpi, reset_editor))
    })
    .flatten();
    if let Some((dpi, reset_editor)) = result {
        unsafe {
            if reset_editor {
                reset_add_button_label(hwnd, false);
                set_ctrl_text(hwnd, ID_REM_TEXT, "");
            }
            clear_rem_hint(hwnd);
            invalidate_rem_card_list(hwnd, dpi);
        }
    }
}

enum ToggleOutcome {
    Updated(i32),
    Done,
    Unsaved,
    None,
}

/// 点击提醒卡片右侧开关时直接切换启停状态并重绘（点保存落盘）。
pub(in crate::settings_dialog) unsafe fn handle_toggle_reminder_at(hwnd: HWND, idx: usize) {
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
            ToggleOutcome::Updated(state.dpi)
        }
        Some(ReminderSlot::Added(_)) => ToggleOutcome::Unsaved,
        None => ToggleOutcome::None,
    })
    .unwrap_or(ToggleOutcome::None);
    match outcome {
        ToggleOutcome::Updated(dpi) => unsafe {
            clear_rem_hint(hwnd);
            invalidate_rem_card_list(hwnd, dpi);
        },
        ToggleOutcome::Done => unsafe {
            set_rem_hint(hwnd, "已完成提醒无需启停", false);
        },
        ToggleOutcome::Unsaved => unsafe {
            set_rem_hint(hwnd, "新增提醒请先点保存后再启停", false);
        },
        ToggleOutcome::None => {}
    }
}

/// 点击提醒卡片主体时选中/取消选中，并回填下方编辑器供直接修改。
pub(in crate::settings_dialog) unsafe fn handle_select_reminder_at(hwnd: HWND, idx: usize) {
    let action = with_active(|state| {
        if idx >= state.reminders.len() {
            return None;
        }
        if state.editing_rem_idx == Some(idx) {
            state.editing_rem_idx = None;
            state.rem_card_state.selected = None;
            return Some((state.dpi, None));
        }
        let extracted = extract_slot_editor(&state.reminders[idx]);
        state.editing_rem_idx = Some(idx);
        state.rem_card_state.selected = Some(idx);
        state.rem_mode = extracted.0;
        state.rem_weekdays = extracted.5.clone();
        Some((state.dpi, Some(extracted)))
    })
    .flatten();
    let Some((dpi, extracted)) = action else {
        return;
    };
    match extracted {
        Some((mode, text, every, window, at, _)) => {
            if let Some(seg) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_REM_MODE) } {
                unsafe {
                    SendMessageW(seg, CB_SETCURSEL_MSG, Some(WPARAM(mode)), None);
                }
            }
            unsafe {
                sync_mode_ui(hwnd);
                set_ctrl_text(hwnd, ID_REM_TEXT, &text);
                if mode == REM_MODE_INTERVAL {
                    set_ctrl_text(hwnd, ID_REM_EVERY, &every);
                    set_ctrl_text(hwnd, ID_REM_WINDOW, &window);
                } else {
                    set_ctrl_text(hwnd, ID_REM_AT, &at);
                }
                reset_add_button_label(hwnd, true);
                set_rem_hint(hwnd, "已回填提醒内容，修改后点「更新」", false);
                invalidate_weekday_pills(hwnd, dpi);
                invalidate_rem_card_list(hwnd, dpi);
            }
        }
        None => unsafe {
            reset_add_button_label(hwnd, false);
            set_ctrl_text(hwnd, ID_REM_TEXT, "");
            clear_rem_hint(hwnd);
            invalidate_rem_card_list(hwnd, dpi);
        },
    }
}

/// 从列表中移除全部已完成已有提醒并标记待保存清理。
pub(in crate::settings_dialog) unsafe fn handle_prune_done_reminders(hwnd: HWND) {
    let (count, dpi, reset_editor) = with_active(|state| {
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
            return (0, state.dpi, false);
        }
        let mut reset_editor = false;
        for &idx in indices.iter().rev() {
            state.reminders.remove(idx);
            if let Some(ed) = state.editing_rem_idx {
                if ed == idx {
                    state.editing_rem_idx = None;
                    state.rem_card_state.selected = None;
                    reset_editor = true;
                } else if ed > idx {
                    state.editing_rem_idx = Some(ed - 1);
                    state.rem_card_state.selected = Some(ed - 1);
                }
            }
        }
        state.remove_reminder_ids.retain(|id| !ids.contains(id));
        state
            .set_reminder_enabled
            .retain(|(id, _)| !ids.contains(id));
        state.prune_done_reminders = true;
        state.rem_card_state.hovered = None;
        state
            .rem_card_state
            .clamp_scroll(&REM_CARD_LIST_SPEC, state.reminders.len());
        (indices.len(), state.dpi, reset_editor)
    })
    .unwrap_or((0, 96, false));
    if count == 0 {
        unsafe {
            set_rem_hint(hwnd, "当前没有已完成提醒", false);
        }
        return;
    }
    let msg = format!("已移除 {count} 条已完成（点保存生效）");
    unsafe {
        if reset_editor {
            reset_add_button_label(hwnd, false);
            set_ctrl_text(hwnd, ID_REM_TEXT, "");
        }
        set_rem_hint(hwnd, &msg, false);
        invalidate_rem_card_list(hwnd, dpi);
    }
}
