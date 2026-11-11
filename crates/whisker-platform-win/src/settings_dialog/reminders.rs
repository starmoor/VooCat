//! 设置面板「定时提醒」多模式（周期 / 每天定点 / 单次定点）交互与时间解析。

use std::time::{SystemTime, UNIX_EPOCH};

use whisker_core::time::UnixMs;
use whisker_platform::settings::{
    NewReminder, SettingsView, format_reminder_row, format_reminder_view_row, new_daily_reminder,
    new_once_reminder, parse_new_reminder_kind,
};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, ES_NUMBER, GetDlgItem, SW_HIDE, SW_SHOW, SendMessageW, SetWindowTextW,
    ShowWindow,
};
use windows::core::PCWSTR;

use crate::{
    timezone::local_offset_secs,
    to_wide,
    ui::{SurfaceRole, invalidate_logical, segmented, set_cue_banner},
};

use super::controls::{Builder, R_REM_AT, R_REM_EVERY, R_REM_LIST, R_REM_TEXT, R_REM_WINDOW, br};
use super::{
    ID_REM_ADD, ID_REM_AT, ID_REM_DEL, ID_REM_EVERY, ID_REM_LIST, ID_REM_MODE, ID_REM_TEXT,
    ID_REM_WINDOW, ID_SEC_REM, ID_UNIT_EVERY, ID_UNIT_MIN, LB_ADDSTRING_MSG, LB_DELETESTRING_MSG,
    LB_GETCURSEL_MSG, ReminderSlot, read_text, with_active,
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

/// 创建「定时提醒」分组卡片内的列表、模式切换分段控件与输入控件。
pub(super) unsafe fn populate_reminders_card(b: &Builder, view: &SettingsView) {
    let seg_fonts = (b.fonts.body, b.fonts.semibold);
    unsafe {
        b.label(ID_SEC_REM, "定时提醒", br(22, 388, 120, 18), true);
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
            "删除选中",
            br(434, 418, 84, 28),
            ButtonKind::Destructive,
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
        b.edit(
            ID_REM_AT,
            "",
            R_REM_AT,
            ES_AUTOHSCROLL as u32,
            "每天时间，如 09:30",
        );
        if let Ok(at_ctrl) = GetDlgItem(Some(b.hwnd), ID_REM_AT) {
            let _ = ShowWindow(at_ctrl, SW_HIDE);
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
    for id in [ID_UNIT_EVERY, ID_REM_EVERY, ID_UNIT_MIN, ID_REM_WINDOW] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = ShowWindow(ctrl, show_interval);
            }
        }
    }
    if let Ok(at_ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_AT) } {
        let cue = if mode == REM_MODE_DAILY {
            "每天时间，如 09:30"
        } else {
            "14:30 或 30m（N分钟后）"
        };
        unsafe {
            set_cue_banner(at_ctrl, cue);
            let _ = ShowWindow(at_ctrl, show_at);
        }
    }
    unsafe { invalidate_logical(hwnd, dpi, 234, 512, 198, 40) };
}

pub(super) unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    if text.is_empty() {
        return;
    }
    let mode = unsafe { GetDlgItem(Some(hwnd), ID_REM_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(REM_MODE_INTERVAL);

    let rem = match mode {
        REM_MODE_DAILY => {
            let raw = unsafe { read_text(hwnd, ID_REM_AT) };
            let Some((h, m)) = parse_hhmm(&raw) else {
                return;
            };
            new_daily_reminder(text, format!("{h:02}:{m:02}"))
        }
        REM_MODE_ONCE => {
            let raw = unsafe { read_text(hwnd, ID_REM_AT) };
            let now_ms = current_unix_ms();
            let offset = local_offset_secs(UnixMs(now_ms));
            let Some((label, at_unix_ms)) = resolve_once_target(&raw, now_ms, offset) else {
                return;
            };
            new_once_reminder(text, label, at_unix_ms)
        }
        _ => {
            let every = unsafe { read_text(hwnd, ID_REM_EVERY) }
                .parse::<u64>()
                .unwrap_or(0);
            if !(1..=1440).contains(&every) {
                return;
            }
            let window = unsafe { read_text(hwnd, ID_REM_WINDOW) };
            let (from, to) = match window.split_once('-') {
                Some((a, b)) if parse_hhmm(a).is_some() && parse_hhmm(b).is_some() => {
                    let (fh, fm) = parse_hhmm(a).unwrap();
                    let (th, tm) = parse_hhmm(b).unwrap();
                    (
                        Some(format!("{fh:02}:{fm:02}")),
                        Some(format!("{th:02}:{tm:02}")),
                    )
                }
                _ => (None, None),
            };
            NewReminder {
                text,
                every_minutes: every,
                from,
                to,
            }
        }
    };

    let display = format_reminder_row(&rem.text, &parse_new_reminder_kind(&rem));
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
            if let ReminderSlot::Existing(existing_id) = state.reminders.remove(idx) {
                state.remove_reminder_ids.push(existing_id);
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_hhmm, parse_once_minutes, resolve_once_target};

    #[test]
    fn parse_hhmm_accepts_ascii_and_fullwidth_colon() {
        assert_eq!(parse_hhmm("9:05"), Some((9, 5)));
        assert_eq!(parse_hhmm("09：30"), Some((9, 30)));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("12:60"), None);
        assert_eq!(parse_hhmm("abc"), None);
    }

    #[test]
    fn parse_once_minutes_accepts_common_suffixes() {
        assert_eq!(parse_once_minutes("15"), Some(15));
        assert_eq!(parse_once_minutes("30m"), Some(30));
        assert_eq!(parse_once_minutes("10分钟后"), Some(10));
        assert_eq!(parse_once_minutes("0"), None);
        assert_eq!(parse_once_minutes("abc"), None);
    }

    #[test]
    fn resolve_once_target_handles_future_past_and_relative_minutes() {
        // UTC 10:00:00 (offset 0)
        let now_ms = 10 * 3600 * 1000;
        let (lbl_fut, ms_fut) = resolve_once_target("14:30", now_ms, 0).unwrap();
        assert_eq!(lbl_fut, "14:30");
        assert_eq!(ms_fut, now_ms + (4 * 3600 + 30 * 60) * 1000);

        let (lbl_past, ms_past) = resolve_once_target("09:00", now_ms, 0).unwrap();
        assert_eq!(lbl_past, "明天 09:00");
        assert_eq!(ms_past, now_ms + 23 * 3600 * 1000);

        let (lbl_rel, ms_rel) = resolve_once_target("30m", now_ms, 0).unwrap();
        assert_eq!(lbl_rel, "10:30");
        assert_eq!(ms_rel, now_ms + 30 * 60_000);
    }
}
