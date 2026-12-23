//! 调试窗口滚动视口的滚轮事件拦截与日志框/下拉列表豁免判断。

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::MSG;

use crate::ui::{
    scale_dpi,
    scroll_pane::{cursor_in_window, handle_wheel_step},
};

use super::{CONTENT_H_LOGICAL, DEBUG_WIN, is_combo_dropped};

/// 在主消息泵分发前按光标命中拦截调试窗滚轮：悬停在 `log_edit` 时交给日志框，否则滚外层视口。
pub(in crate::debug_window) unsafe fn intercept_wheel(host: HWND, msg: &mut MSG) -> bool {
    if !super::super::is_debug_window(msg.hwnd) || !cursor_in_window(host, msg.lParam) {
        return false;
    }
    let handles = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((
                w.ctrls.pass_mode,
                w.ctrls.cli_say_kind_combo,
                w.ctrls.cli_micro_combo,
                w.ctrls.log_edit,
            ))
        })
        .ok()
        .flatten();
    let Some((pass_mode, cli_say_kind_combo, cli_micro_combo, log_edit)) = handles else {
        return false;
    };
    if unsafe {
        is_combo_dropped(pass_mode)
            || is_combo_dropped(cli_say_kind_combo)
            || is_combo_dropped(cli_micro_combo)
    } {
        return false;
    }
    if cursor_in_window(log_edit, msg.lParam) {
        msg.hwnd = log_edit;
        return false;
    }
    unsafe { handle_wheel(msg.wParam, msg.lParam) }
}

/// 响应鼠标滚轮；下拉列表展开或光标悬停在日志框内时返回 `false` 交给默认过程处理。
pub(in crate::debug_window) unsafe fn handle_wheel(wparam: WPARAM, lparam: LPARAM) -> bool {
    let ctx = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((
                w.ctrls.scroll_pane,
                w.ctrls.pass_mode,
                w.ctrls.cli_say_kind_combo,
                w.ctrls.cli_micro_combo,
                w.ctrls.log_edit,
                w.dpi,
                w.scroll,
            ))
        })
        .ok()
        .flatten();
    let Some((
        pane,
        pass_mode,
        cli_say_kind_combo,
        cli_micro_combo,
        log_edit,
        dpi,
        mut scroll_state,
    )) = ctx
    else {
        return false;
    };
    if pane.is_invalid()
        || unsafe {
            is_combo_dropped(pass_mode)
                || is_combo_dropped(cli_say_kind_combo)
                || is_combo_dropped(cli_micro_combo)
        }
        || cursor_in_window(log_edit, lparam)
    {
        return false;
    }
    scroll_state.content_h_px = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    let consumed = unsafe { handle_wheel_step(pane, &mut scroll_state, dpi, wparam) };
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll = scroll_state;
        }
    });
    consumed
}
