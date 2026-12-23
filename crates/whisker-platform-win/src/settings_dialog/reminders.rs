//! 设置面板「定时提醒」多模式（周期 / 每天定点 / 单次定点）交互与时间解析。
//! 子模块导航：按钮与卡片动作响应 `actions`、时间解析与输入校验 `parse`、单元测试 `tests`。

use whisker_platform::settings::SettingsView;
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, ES_NUMBER, GetDlgItem, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SetWindowPos, SetWindowTextW, ShowWindow,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{SurfaceRole, scale_dpi, segmented, set_cue_banner},
};

use super::controls::{
    Builder, HEADER_H, PAGE_FOCUS_REM, R_REM_AT, R_REM_EVERY, R_REM_HINT, R_REM_PRUNE, R_REM_TEXT,
    R_REM_WINDOW, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br, rem_at_frame,
};
use super::focus_rem::{REM_CARD_LIST_SPEC, WEEKDAY_PILL_SPEC};
use super::sidebar::SIDEBAR_W;
use super::{
    ID_REM_ADD, ID_REM_AT, ID_REM_EVERY, ID_REM_HINT, ID_REM_MODE, ID_REM_PRUNE, ID_REM_TEXT,
    ID_REM_WINDOW, ID_SEC_REM, ID_UNIT_EVERY, ID_UNIT_MIN, get_ctrl, invalidate_page_rect,
    with_active,
};

mod actions;
mod parse;
pub(super) use actions::{
    handle_add_reminder, handle_prune_done_reminders, handle_remove_reminder_at,
    handle_select_reminder_at, handle_toggle_reminder_at,
};
pub(super) use parse::{REM_MODE_DAILY, REM_MODE_INTERVAL, REM_MODE_ONCE, validate_new_reminder};
#[cfg(test)]
use parse::{parse_hhmm, parse_once_minutes, resolve_once_target};

/// 使自绘提醒卡片列表区域失效重绘。
pub(super) unsafe fn invalidate_rem_card_list(_hwnd: HWND, dpi: i32) {
    let r = REM_CARD_LIST_SPEC.rect;
    unsafe {
        invalidate_page_rect(
            dpi,
            r.x.floor() as i32,
            r.y.floor() as i32,
            r.w.ceil() as i32,
            r.h.ceil() as i32,
        );
    }
}

/// 使自绘星期多选胶囊区域失效重绘。
pub(super) unsafe fn invalidate_weekday_pills(_hwnd: HWND, dpi: i32) {
    let r = WEEKDAY_PILL_SPEC.rect;
    unsafe {
        invalidate_page_rect(
            dpi,
            r.x.floor() as i32,
            r.y.floor() as i32,
            r.w.ceil() as i32,
            r.h.ceil() as i32,
        );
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
    let Some(ctrl) = (unsafe { get_ctrl(hwnd, ID_REM_HINT) }) else {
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

/// 创建「定时提醒」卡片内的模式切换分段控件与输入控件（Page 5 Card 1；列表与星期胶囊由 `paint_and_dpi` 自绘）。
pub(super) unsafe fn populate_reminders_card(b: &Builder, _view: &SettingsView) {
    unsafe {
        b.label(ID_SEC_REM, "定时提醒", br(212, 222, 88, 18), true);
        let _ = b.button(
            ID_REM_PRUNE,
            "清理已完成",
            R_REM_PRUNE,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.segmented(
            ID_REM_MODE,
            br(212, 428, 216, 26),
            &["周期", "每天", "单次"],
            0,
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
            "提醒内容，如：喝口水（点击上方卡片可编辑）",
        );
        let _ = b.button(
            ID_REM_ADD,
            "添加",
            br(648, 464, 96, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        b.label(ID_UNIT_EVERY, "每", br(212, 508, 16, 18), false);
        b.edit(ID_REM_EVERY, "45", R_REM_EVERY, ES_NUMBER as u32, "");
        b.label(ID_UNIT_MIN, "分", br(292, 508, 16, 18), false);
        b.edit(
            ID_REM_WINDOW,
            "",
            R_REM_WINDOW,
            ES_AUTOHSCROLL as u32,
            "09:00-18:00",
        );
        b.edit(ID_REM_AT, "", R_REM_AT, ES_AUTOHSCROLL as u32, "09:30");
        if let Ok(at_ctrl) = GetDlgItem(Some(b.pane), ID_REM_AT) {
            let _ = ShowWindow(at_ctrl, SW_HIDE);
        }
    }
}

/// 根据「周期 / 每天 / 单次」分段控件选中态切换可见输入控件、占位提示与自绘星期胶囊。
pub(super) unsafe fn sync_mode_ui(hwnd: HWND) {
    let mode = unsafe { get_ctrl(hwnd, ID_REM_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(REM_MODE_INTERVAL);
    let (dpi, on_page, scroll_pos) = with_active(|s| {
        s.rem_mode = mode;
        s.pane_cache = None;
        (s.dpi, s.active_page == PAGE_FOCUS_REM, s.scroll.scroll_pos)
    })
    .unwrap_or((96, false, 0));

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
    for id in [ID_UNIT_EVERY, ID_REM_EVERY, ID_UNIT_MIN, ID_REM_WINDOW] {
        if let Some(ctrl) = unsafe { get_ctrl(hwnd, id) } {
            unsafe {
                let _ = ShowWindow(ctrl, show_interval);
            }
        }
    }
    if let Some(at_ctrl) = unsafe { get_ctrl(hwnd, ID_REM_AT) } {
        let inner = rem_at_frame(mode).edit_inner();
        let cue = if mode == REM_MODE_DAILY {
            "09:30"
        } else {
            "14:30 或 30m（N分钟后）"
        };
        unsafe {
            let _ = SetWindowPos(
                at_ctrl,
                None,
                scale_dpi(inner.x - SIDEBAR_W, dpi),
                scale_dpi(inner.y - HEADER_H, dpi) - scroll_pos,
                scale_dpi(inner.w, dpi),
                scale_dpi(inner.h, dpi),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            set_cue_banner(at_ctrl, cue);
            let _ = ShowWindow(at_ctrl, show_at);
        }
    }
    unsafe {
        clear_rem_hint(hwnd);
        invalidate_page_rect(dpi, 206, 498, 444, 38);
    }
}

#[cfg(test)]
mod tests;
