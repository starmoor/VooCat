//! 设置面板「定时提醒」多模式（周期 / 每天定点 / 单次定点）交互与时间解析。
//! 子模块导航：按钮动作响应 `actions`、时间解析与输入校验 `parse`、单元测试 `tests`。

use whisker_platform::settings::{SettingsView, format_reminder_view_row};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, ES_NUMBER, GetDlgItem, SW_HIDE, SW_SHOW, SendMessageW, SetWindowTextW,
    ShowWindow,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{SurfaceRole, invalidate_logical, move_child, segmented, set_cue_banner},
};

use super::controls::PAGE_COMPANION;

use super::controls::{
    Builder, R_REM_AT, R_REM_DAYS, R_REM_DEL, R_REM_EVERY, R_REM_HINT, R_REM_LIST, R_REM_PRUNE,
    R_REM_TEXT, R_REM_TOGGLE, R_REM_WINDOW, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br, rem_at_frame,
};
use super::{
    ID_REM_ADD, ID_REM_AT, ID_REM_DAYS, ID_REM_DEL, ID_REM_EVERY, ID_REM_HINT, ID_REM_LIST,
    ID_REM_MODE, ID_REM_PRUNE, ID_REM_TEXT, ID_REM_TOGGLE, ID_REM_WINDOW, ID_SEC_REM,
    ID_UNIT_EVERY, ID_UNIT_MIN, LB_ADDSTRING_MSG, with_active,
};

mod actions;
mod parse;
pub(super) use actions::{
    handle_add_reminder, handle_prune_done_reminders, handle_remove_reminder,
    handle_toggle_reminder,
};
pub(super) use parse::{REM_MODE_DAILY, REM_MODE_INTERVAL, REM_MODE_ONCE, validate_new_reminder};
#[cfg(test)]
use parse::{parse_hhmm, parse_once_minutes, resolve_once_target};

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

/// 创建「定时提醒」卡片内的列表、模式切换分段控件与输入控件（Page 0 Card 1）。
pub(super) unsafe fn populate_reminders_card(b: &Builder, view: &SettingsView) {
    let seg_fonts = (b.fonts.body, b.fonts.semibold);
    unsafe {
        b.label(ID_SEC_REM, "定时提醒", br(212, 222, 88, 18), true);
        let _ = b.button(
            ID_REM_PRUNE,
            "清理已完成",
            R_REM_PRUNE,
            ButtonKind::Secondary,
            SurfaceRole::Card,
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
            ID_REM_TOGGLE,
            "停用/启用",
            R_REM_TOGGLE,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_REM_DEL,
            "删除",
            R_REM_DEL,
            ButtonKind::Destructive,
            SurfaceRole::Card,
        );
        let _ = segmented::create_segmented(
            b.hwnd,
            b.inst,
            seg_fonts,
            b.dpi,
            &segmented::SegmentedSpec {
                labels: &["周期", "每天", "单次"],
                selected: 0,
                bg: SurfaceRole::Card,
                x: 212,
                y: 316,
                w: 216,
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
        b.label(ID_UNIT_EVERY, "每", br(434, 356, 16, 18), false);
        b.edit(ID_REM_EVERY, "45", R_REM_EVERY, ES_NUMBER as u32, "");
        b.label(ID_UNIT_MIN, "分", br(504, 356, 16, 18), false);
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
            br(648, 352, 96, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
    }
}

/// 根据「周期 / 每天 / 单次」分段控件选中态切换可见输入控件与占位提示。
pub(super) unsafe fn sync_mode_ui(hwnd: HWND) {
    let mode = unsafe { GetDlgItem(Some(hwnd), ID_REM_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(REM_MODE_INTERVAL);
    let (dpi, on_page) = with_active(|s| {
        s.rem_mode = mode;
        (s.dpi, s.active_page == PAGE_COMPANION)
    })
    .unwrap_or((96, true));

    let show_interval = if on_page && mode == REM_MODE_INTERVAL {
        SW_SHOW
    } else {
        SW_HIDE
    };
    let show_at = if on_page && mode != REM_MODE_INTERVAL {
        SW_SHOW
    } else {
        SW_HIDE
    };
    let show_days = if on_page && mode == REM_MODE_DAILY {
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
        invalidate_logical(hwnd, dpi, 428, 348, 220, 36);
    }
}

#[cfg(test)]
mod tests;
