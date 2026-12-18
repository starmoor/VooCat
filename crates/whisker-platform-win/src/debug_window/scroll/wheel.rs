//! 调试窗口滚动视口的滚轮事件拦截、亚像素余数累加与命中判断。

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, MSG};

use super::{DEBUG_WIN, LINE_STEP_LOGICAL, is_combo_dropped, set_scroll_pos};
use crate::ui::scale_dpi;

const WHEEL_DELTA_UNITS: i64 = 120;

/// 累加高分辨率/远程滚轮的亚像素余数：不足 1px 返回 `0` 不触发重绘，方向反转时清零余数。
fn accumulate_wheel_step(rem: i32, delta: i32, line: i32) -> (i32, i32) {
    if delta == 0 || line <= 0 {
        return (0, rem);
    }
    let numer = -i64::from(delta) * 3 * i64::from(line);
    let base = if rem != 0 && (rem > 0) == (numer > 0) {
        i64::from(rem)
    } else {
        0
    };
    let total = base.saturating_add(numer);
    let step = (total / WHEEL_DELTA_UNITS).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let next_rem = (total % WHEEL_DELTA_UNITS) as i32;
    (step, next_rem)
}

fn cursor_in_window(hwnd: HWND, lparam: LPARAM) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return false;
    }
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

pub(super) fn set_wheel_rem(rem: i32) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.wheel_rem = rem;
        }
    });
}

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
    let state = DEBUG_WIN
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
                w.scroll_pos,
                w.wheel_rem,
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
        old_pos,
        old_rem,
    )) = state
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
    let delta = ((wparam.0 >> 16) as u16) as i16 as i32;
    if delta == 0 {
        return true;
    }
    let line = scale_dpi(LINE_STEP_LOGICAL, dpi).max(1);
    let (step, next_rem) = accumulate_wheel_step(old_rem, delta, line);
    set_wheel_rem(next_rem);
    if step == 0 {
        return true;
    }
    unsafe { set_scroll_pos(pane, old_pos.saturating_add(step)) };
    true
}

#[cfg(test)]
mod tests {
    use super::accumulate_wheel_step;

    #[test]
    fn wheel_remainder_accumulates_and_resets_on_reverse() {
        // 标准一格（120）滚动 3 行 = 84px，无余数。
        assert_eq!(accumulate_wheel_step(0, -120, 28), (84, 0));
        assert_eq!(accumulate_wheel_step(0, 120, 28), (-84, 0));
        // 微小增量不足 1px 时返回 0 且保留余数，第二次跨过 120 后输出 1px。
        let (s1, r1) = accumulate_wheel_step(0, 1, 28);
        assert_eq!((s1, r1), (0, -84));
        let (s2, r2) = accumulate_wheel_step(r1, 1, 28);
        assert_eq!((s2, r2), (-1, -48));
        // 方向反转时先清零旧余数再累加。
        assert_eq!(accumulate_wheel_step(r2, -1, 28), (0, 84));
        assert_eq!(accumulate_wheel_step(r2, 0, 28), (0, r2));
    }
}
