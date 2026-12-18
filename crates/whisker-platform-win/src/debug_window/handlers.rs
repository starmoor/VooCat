//! 调试窗口的消息过程、脏标记追踪、焦点环联动与命令分发。
//! 子模块导航：表单解析与即时提交 `form`。

use std::sync::atomic::Ordering;

use whisker_platform::debug::{DebugAction, DebugSnapshot};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CBN_SELCHANGE, DefWindowProcW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, MINMAXINFO,
    SW_HIDE, SendMessageW, ShowWindow, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_MOUSEWHEEL, WM_PAINT, WM_SETTINGCHANGE, WM_SIZE,
};

use crate::ui::{DM_GETDEFID, def_id_result, theme};

use super::{
    CtrlSet, DEBUG_HWND, DEBUG_WIN, EM_SETSEL_MSG, ID_APPLY, ID_CANCEL, ID_CLEAR,
    ID_DIRECT_EDIT_BASE, ID_FIX_ENV, ID_FIX_WEIGHTS, ID_LOG_CLEAR, ID_LOG_COPY, ID_LOG_EDIT,
    ID_OV_CHK_BASE, ID_OV_EDIT_BASE, ID_PASS_MODE, ID_PASS_NO_EXIT, ID_SET_GAZE, ID_SET_TERRAIN,
    ID_TRIGGER_BASE, NUM_DIRECT, NUM_EDITS, NUM_OVERRIDE, NUM_TRIGGERS, POMO_BTNS, SYNCING,
    TRIGGERS, WM_COPY_MSG, is_checked,
    layout::{scroll_edit_to_end, set_text_if_changed},
    paint, push_action, rebuild_for_dpi, scroll,
};

mod form;

pub(super) unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint::paint_host(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(ID_APPLY),
        WM_DRAWITEM => unsafe { paint::handle_draw_item(lparam.0) }
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            unsafe { paint::handle_ctlcolor(msg, wparam.0, lparam.0, false) }
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            unsafe { rebuild_for_dpi(hwnd, new_dpi, suggested) };
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe { hide_window(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            DEBUG_HWND.store(0, Ordering::Relaxed);
            let _ = DEBUG_WIN.try_with(|slot| {
                if let Ok(mut g) = slot.try_borrow_mut()
                    && let Some(win) = g.as_mut()
                {
                    win.hwnd = HWND::default();
                    win.visible = false;
                    win.dirty = [false; NUM_EDITS];
                    win.wheel_rem = 0;
                    win.pane_cache = None;
                }
            });
            LRESULT(0)
        }
        WM_SIZE => {
            unsafe { scroll::sync_layout(hwnd) };
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let limits = DEBUG_WIN
                .try_with(|slot| {
                    let g = slot.try_borrow().ok()?;
                    let w = g.as_ref()?;
                    Some((w.outer_w, w.min_outer_h, w.max_outer_h))
                })
                .ok()
                .flatten();
            if let Some((ow, min_h, max_h)) = limits
                && lparam.0 != 0
            {
                let mmi = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = ow;
                mmi.ptMaxTrackSize.x = ow;
                mmi.ptMinTrackSize.y = min_h;
                mmi.ptMaxTrackSize.y = max_h;
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEWHEEL => {
            if unsafe { scroll::handle_wheel(wparam, lparam) } {
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            unsafe { handle_command(hwnd, id, notify) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn hide_window(hwnd: HWND) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            win.visible = false;
            win.dirty = [false; NUM_EDITS];
            win.wheel_rem = 0;
            win.pane_cache = None;
        }
    });
    // SAFETY: 释放 DEBUG_WIN 借用后再隐藏窗口。
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

fn snapshot_ctx() -> Option<(CtrlSet, Option<DebugSnapshot>, [bool; NUM_EDITS])> {
    DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let win = g.as_ref()?;
            Some((win.ctrls, win.snapshot.clone(), win.dirty))
        })
        .ok()
        .flatten()
}

fn set_dirty(idx: usize, val: bool) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
            && idx < NUM_EDITS
        {
            win.dirty[idx] = val;
        }
    });
}

fn clear_all_dirty() {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            win.dirty = [false; NUM_EDITS];
        }
    });
}

fn clear_override_dirty() {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            for d in &mut win.dirty[NUM_DIRECT..] {
                *d = false;
            }
        }
    });
}

fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let prev_next = DEBUG_WIN
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let w = g.as_mut()?;
            let prev = w.focused_id;
            let next = if gained {
                id
            } else if prev == id {
                0
            } else {
                prev
            };
            w.focused_id = next;
            (prev != next).then_some((prev, next))
        })
        .ok()
        .flatten();
    if let Some((prev, next)) = prev_next {
        for t in [prev, next] {
            if t == ID_LOG_EDIT {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            } else if t != 0 {
                unsafe { paint::invalidate_pane_edit(t) };
            }
        }
    }
}

unsafe fn handle_command(hwnd: HWND, id: i32, notify: u32) {
    if notify == EN_SETFOCUS || notify == EN_KILLFOCUS {
        update_focus_ring(hwnd, id, notify == EN_SETFOCUS);
        return;
    }
    if notify == EN_CHANGE {
        if SYNCING.try_with(|c| c.get()).unwrap_or(false) {
            return;
        }
        if (ID_DIRECT_EDIT_BASE..ID_DIRECT_EDIT_BASE + NUM_DIRECT as i32).contains(&id) {
            set_dirty((id - ID_DIRECT_EDIT_BASE) as usize, true);
        } else if (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id) {
            set_dirty(NUM_DIRECT + (id - ID_OV_EDIT_BASE) as usize, true);
        }
        return;
    }
    if notify == CBN_SELCHANGE && id == ID_PASS_MODE {
        if !SYNCING.try_with(|c| c.get()).unwrap_or(false) {
            unsafe { form::submit_toggle(id) };
        }
        return;
    }
    if notify != BN_CLICKED {
        return;
    }
    if id == ID_CANCEL {
        unsafe { hide_window(hwnd) };
        return;
    }
    if id == ID_APPLY {
        unsafe { form::submit_apply() };
        return;
    }
    if id == ID_CLEAR {
        clear_override_dirty();
        push_action(DebugAction::ClearOverrides);
        return;
    }
    if id == ID_LOG_CLEAR {
        push_action(DebugAction::ClearLog);
        return;
    }
    if id == ID_LOG_COPY {
        if let Some((ctrls, _, _)) = snapshot_ctx()
            && !ctrls.log_edit.is_invalid()
        {
            unsafe {
                SendMessageW(
                    ctrls.log_edit,
                    EM_SETSEL_MSG,
                    Some(WPARAM(0)),
                    Some(LPARAM(-1)),
                );
                SendMessageW(
                    ctrls.log_edit,
                    WM_COPY_MSG,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                scroll_edit_to_end(ctrls.log_edit);
                set_text_if_changed(ctrls.feedback, "已复制调试日志");
            }
        }
        return;
    }
    if (ID_TRIGGER_BASE..ID_TRIGGER_BASE + NUM_TRIGGERS as i32).contains(&id) {
        let (_, trigger) = TRIGGERS[(id - ID_TRIGGER_BASE) as usize];
        push_action(DebugAction::Trigger(trigger));
        return;
    }
    if let Some((_, _, _, _, action)) = POMO_BTNS.iter().find(|b| b.3 == id) {
        push_action(action.clone());
        return;
    }
    if unsafe { super::cli_bar::handle_click(id) } {
        return;
    }
    if SYNCING.try_with(|c| c.get()).unwrap_or(false) {
        return;
    }
    if id == ID_FIX_ENV || id == ID_FIX_WEIGHTS || id == ID_PASS_NO_EXIT {
        unsafe { form::submit_toggle(id) };
        return;
    }
    if id == ID_SET_TERRAIN || id == ID_SET_GAZE {
        let Some((ctrls, _, _)) = snapshot_ctx() else {
            return;
        };
        let action = if id == ID_SET_TERRAIN {
            DebugAction::SetWindowTerrain(unsafe { is_checked(ctrls.set_terrain) })
        } else {
            DebugAction::SetGazeAction(unsafe { is_checked(ctrls.set_gaze) })
        };
        push_action(action);
        return;
    }
    if (ID_OV_CHK_BASE..ID_OV_CHK_BASE + NUM_OVERRIDE as i32).contains(&id) {
        let oi = (id - ID_OV_CHK_BASE) as usize;
        let Some((ctrls, _, _)) = snapshot_ctx() else {
            return;
        };
        unsafe {
            let checked = is_checked(ctrls.ov_checks[oi]);
            let edit = ctrls.ov_edits[oi];
            let _ = EnableWindow(edit, checked);
            paint::invalidate_pane_edit(ID_OV_EDIT_BASE + oi as i32);
            if checked {
                let _ = SetFocus(Some(edit));
                SendMessageW(edit, EM_SETSEL_MSG, Some(WPARAM(0)), Some(LPARAM(-1)));
            } else {
                set_dirty(NUM_DIRECT + oi, false);
            }
            form::submit_toggle(id);
        }
    }
}
