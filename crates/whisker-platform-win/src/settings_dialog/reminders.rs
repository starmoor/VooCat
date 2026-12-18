//! 设置面板「定时提醒」多模式（周期 / 每天定点 / 单次定点）交互与时间解析。
//! 子模块导航：单元测试 `tests`。

use std::time::{SystemTime, UNIX_EPOCH};

use whisker_core::time::UnixMs;
use whisker_platform::settings::{
    NewReminder, SettingsView, format_reminder_new_row, format_reminder_view_row,
    new_daily_reminder, new_once_reminder, parse_weekdays_input,
};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, ES_NUMBER, GetDlgItem, SW_HIDE, SW_SHOW, SendMessageW, SetWindowTextW,
    ShowWindow,
};
use windows::core::PCWSTR;

use crate::{
    timezone::local_offset_secs,
    to_wide,
    ui::{SurfaceRole, invalidate_logical, move_child, segmented, set_cue_banner},
};

use super::controls::{
    Builder, R_REM_AT, R_REM_DAYS, R_REM_DEL, R_REM_EVERY, R_REM_HINT, R_REM_LIST, R_REM_PRUNE,
    R_REM_TEXT, R_REM_TOGGLE, R_REM_WINDOW, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br, rem_at_frame,
};
use super::{
    ID_REM_ADD, ID_REM_AT, ID_REM_DAYS, ID_REM_DEL, ID_REM_EVERY, ID_REM_HINT, ID_REM_LIST,
    ID_REM_MODE, ID_REM_PRUNE, ID_REM_TEXT, ID_REM_TOGGLE, ID_REM_WINDOW, ID_SEC_REM,
    ID_UNIT_EVERY, ID_UNIT_MIN, LB_ADDSTRING_MSG, LB_DELETESTRING_MSG, LB_GETCURSEL_MSG,
    LB_INSERTSTRING_MSG, LB_SETCURSEL_MSG, ReminderSlot, read_text, with_active,
};

pub(super) const REM_MODE_INTERVAL: usize = 0;
pub(super) const REM_MODE_DAILY: usize = 1;
pub(super) const REM_MODE_ONCE: usize = 2;

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 解析 `HH:MM`（兼容中文冒号与单位数小时），返回 `(hour, minute)`。
pub(super) fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let normalized = raw.trim().replace('：', ":");
    let (h_str, m_str) = normalized.split_once(':')?;
    let h: u32 = h_str.trim().parse().ok()?;
    let m: u32 = m_str.trim().parse().ok()?;
    (h < 24 && m < 60).then_some((h, m))
}

/// 解析单次提醒的相对分钟数（如 `30`、`30m`、`30分`、`30分钟`、`30分钟后`），范围 `1..=10080`。
pub(super) fn parse_once_minutes(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let num = trimmed
        .strip_suffix("分钟后")
        .or_else(|| trimmed.strip_suffix("分钟"))
        .or_else(|| trimmed.strip_suffix("分后"))
        .or_else(|| trimmed.strip_suffix('分'))
        .or_else(|| trimmed.strip_suffix("min"))
        .or_else(|| trimmed.strip_suffix("MIN"))
        .or_else(|| trimmed.strip_suffix('m'))
        .or_else(|| trimmed.strip_suffix('M'))
        .unwrap_or(trimmed)
        .trim();
    let mins: u64 = num.parse().ok()?;
    (1..=10_080).contains(&mins).then_some(mins)
}

/// 解析单次定点提醒输入，支持 `HH:MM`（今日已过则顺延明日）或 `N 分钟后`。
/// 返回 `(显示标签, 目标 unix_ms)`。
pub(super) fn resolve_once_target(
    raw: &str,
    now_unix_ms: u64,
    offset_secs: i32,
) -> Option<(String, u64)> {
    if let Some((h, m)) = parse_hhmm(raw) {
        let local_secs = (now_unix_ms / 1000) as i64 + i64::from(offset_secs);
        let day_secs = local_secs.rem_euclid(86_400);
        let target_secs = i64::from(h * 3600 + m * 60);
        let (delta_secs, label) = if target_secs > day_secs {
            (target_secs - day_secs, format!("{h:02}:{m:02}"))
        } else {
            (
                86_400 - day_secs + target_secs,
                format!("明天 {h:02}:{m:02}"),
            )
        };
        let target_ms = now_unix_ms.saturating_add((delta_secs as u64).saturating_mul(1000));
        return Some((label, target_ms));
    }
    let mins = parse_once_minutes(raw)?;
    let target_ms = now_unix_ms.saturating_add(mins.saturating_mul(60_000));
    let local_target = (target_ms / 1000) as i64 + i64::from(offset_secs);
    let day_secs = local_target.rem_euclid(86_400);
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    Some((format!("{h:02}:{m:02}"), target_ms))
}

/// 校验并构造新增提醒条目；非法输入返回面向用户的中文提示，提醒文本统一 `trim()`。
#[allow(clippy::too_many_arguments)]
pub(super) fn validate_new_reminder(
    mode: usize,
    text: &str,
    at_raw: &str,
    days_raw: &str,
    every_raw: &str,
    window_raw: &str,
    now_unix_ms: u64,
    offset_secs: i32,
) -> Result<NewReminder, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err("请先填写提醒内容");
    }
    match mode {
        REM_MODE_DAILY => {
            let Some((h, m)) = parse_hhmm(at_raw) else {
                return Err("请输入每天时间，如 09:30");
            };
            let days_trimmed = days_raw.trim();
            let weekdays = if days_trimmed.is_empty() {
                None
            } else {
                let parsed = parse_weekdays_input(days_trimmed)
                    .map_err(|_| "星期格式如 工作日、1,3,5、mon-fri")?;
                (!parsed.is_empty()).then_some(parsed)
            };
            Ok(
                new_daily_reminder(text.to_string(), format!("{h:02}:{m:02}"))
                    .with_weekdays(weekdays),
            )
        }
        REM_MODE_ONCE => {
            let Some((label, at_unix_ms)) = resolve_once_target(at_raw, now_unix_ms, offset_secs)
            else {
                return Err("请输入 14:30 或 30m（1–10080 分）");
            };
            Ok(new_once_reminder(text.to_string(), label, at_unix_ms))
        }
        _ => {
            let every = every_raw.trim().parse::<u64>().unwrap_or(0);
            if !(1..=1440).contains(&every) {
                return Err("间隔需为 1–1440 分钟");
            }
            let window = window_raw.trim();
            let (from, to) = if window.is_empty() {
                (None, None)
            } else {
                let Some((a, b)) = window.split_once('-') else {
                    return Err("时段格式 09:00-18:00，留空为全天");
                };
                let (Some((fh, fm)), Some((th, tm))) = (parse_hhmm(a), parse_hhmm(b)) else {
                    return Err("时段格式 09:00-18:00，留空为全天");
                };
                (
                    Some(format!("{fh:02}:{fm:02}")),
                    Some(format!("{th:02}:{tm:02}")),
                )
            };
            Ok(NewReminder {
                text: text.to_string(),
                every_minutes: every,
                from,
                to,
                weekdays: None,
            })
        }
    }
}

/// 更新提醒区域的提示标签文本与强调态并重绘（调用前须确保未持有 `ACTIVE` 借用）。
unsafe fn set_rem_hint(hwnd: HWND, text: &str, is_error: bool) {
    let color_changed = with_active(|s| {
        let prev = s.rem_hint_is_error;
        s.rem_hint_is_error = is_error;
        prev != is_error
    })
    .unwrap_or(false);
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_HINT) }) else {
        return;
    };
    if !color_changed && unsafe { crate::window_text(ctrl) } == text {
        return;
    }
    let wide = to_wide(text);
    // SAFETY: 句柄由当前 UI 线程创建且未持有 `ACTIVE` 借用；擦除背景避免旧提示残影。
    unsafe {
        let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
        let _ = InvalidateRect(Some(ctrl), None, true);
    }
}

/// 清空提醒区域的校验提示标签（调用前须确保未持有 `ACTIVE` 借用）。
pub(super) unsafe fn clear_rem_hint(hwnd: HWND) {
    unsafe { set_rem_hint(hwnd, "", false) };
}

/// 创建「定时提醒」分组卡片内的列表、模式切换分段控件与输入控件。
pub(super) unsafe fn populate_reminders_card(b: &Builder, view: &SettingsView) {
    let seg_fonts = (b.fonts.body, b.fonts.semibold);
    unsafe {
        b.label(ID_SEC_REM, "定时提醒", br(22, 388, 120, 18), true);
        let _ = b.button(
            ID_REM_PRUNE,
            "清理已完成",
            R_REM_PRUNE,
            ButtonKind::Secondary,
            SurfaceRole::Window,
        );
        let rem_list = b.listbox(ID_REM_LIST, R_REM_LIST);
        for rem in &view.reminders {
            let line = format_reminder_view_row(rem);
            let w = to_wide(&line);
            SendMessageW(
                rem_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
        let _ = b.button(
            ID_REM_DEL,
            "删除",
            R_REM_DEL,
            ButtonKind::Destructive,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_REM_TOGGLE,
            "停用/启用",
            R_REM_TOGGLE,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = segmented::create_segmented(
            b.hwnd,
            b.inst,
            seg_fonts,
            b.dpi,
            &segmented::SegmentedSpec {
                labels: &["周期", "每天定点", "单次定点"],
                selected: 0,
                bg: SurfaceRole::Card,
                x: 30,
                y: 484,
                w: 240,
                h: 26,
                id: ID_REM_MODE,
            },
        );
        b.label_with(
            ID_REM_HINT,
            "",
            R_REM_HINT,
            b.fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.edit(
            ID_REM_TEXT,
            "",
            R_REM_TEXT,
            ES_AUTOHSCROLL as u32,
            "提醒内容，如：喝口水",
        );
        b.label(ID_UNIT_EVERY, "每", br(240, 523, 16, 18), false);
        b.edit(ID_REM_EVERY, "45", R_REM_EVERY, ES_NUMBER as u32, "");
        b.label(ID_UNIT_MIN, "分", br(308, 523, 16, 18), false);
        b.edit(
            ID_REM_WINDOW,
            "",
            R_REM_WINDOW,
            ES_AUTOHSCROLL as u32,
            "09:00-18:00",
        );
        b.edit(ID_REM_AT, "", R_REM_AT, ES_AUTOHSCROLL as u32, "09:30");
        if let Ok(at_ctrl) = GetDlgItem(Some(b.hwnd), ID_REM_AT) {
            let _ = ShowWindow(at_ctrl, SW_HIDE);
        }
        b.edit(
            ID_REM_DAYS,
            "",
            R_REM_DAYS,
            ES_AUTOHSCROLL as u32,
            "每天/工作日/1,3,5",
        );
        if let Ok(days_ctrl) = GetDlgItem(Some(b.hwnd), ID_REM_DAYS) {
            let _ = ShowWindow(days_ctrl, SW_HIDE);
        }
        let _ = b.button(
            ID_REM_ADD,
            "添加",
            br(434, 518, 84, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
    }
}

/// 根据「周期 / 每天定点 / 单次定点」分段控件选中态切换可见输入控件与占位提示。
pub(super) unsafe fn sync_mode_ui(hwnd: HWND) {
    let mode = unsafe { GetDlgItem(Some(hwnd), ID_REM_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(REM_MODE_INTERVAL);
    let dpi = with_active(|s| {
        s.rem_mode = mode;
        s.dpi
    })
    .unwrap_or(96);

    let show_interval = if mode == REM_MODE_INTERVAL {
        SW_SHOW
    } else {
        SW_HIDE
    };
    let show_at = if mode == REM_MODE_INTERVAL {
        SW_HIDE
    } else {
        SW_SHOW
    };
    let show_days = if mode == REM_MODE_DAILY {
        SW_SHOW
    } else {
        SW_HIDE
    };
    for id in [ID_UNIT_EVERY, ID_REM_EVERY, ID_UNIT_MIN, ID_REM_WINDOW] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = ShowWindow(ctrl, show_interval);
            }
        }
    }
    if let Ok(at_ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_AT) } {
        let inner = rem_at_frame(mode).edit_inner();
        let cue = if mode == REM_MODE_DAILY {
            "09:30"
        } else {
            "14:30 或 30m（N分钟后）"
        };
        unsafe {
            move_child(at_ctrl, dpi, inner.x, inner.y, inner.w, inner.h);
            set_cue_banner(at_ctrl, cue);
            let _ = ShowWindow(at_ctrl, show_at);
        }
    }
    if let Ok(days_ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_DAYS) } {
        unsafe {
            let _ = ShowWindow(days_ctrl, show_days);
        }
    }
    unsafe {
        clear_rem_hint(hwnd);
        invalidate_logical(hwnd, dpi, 234, 512, 198, 40);
    }
}

pub(super) unsafe fn handle_add_reminder(hwnd: HWND) {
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

pub(super) unsafe fn handle_remove_reminder(hwnd: HWND) {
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
pub(super) unsafe fn handle_toggle_reminder(hwnd: HWND) {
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
pub(super) unsafe fn handle_prune_done_reminders(hwnd: HWND) {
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

#[cfg(test)]
mod tests;
