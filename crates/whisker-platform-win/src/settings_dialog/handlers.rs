//! 原生 Win32 设置面板的控件创建、消息分发与提醒/实例操作辅助函数。

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn add_control(
    parent: HWND,
    inst: HINSTANCE,
    font: HFONT,
    class: &str,
    text: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
) -> HWND {
    let wc = to_wide(class);
    let wt = to_wide(text);
    let ctrl = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(wc.as_ptr()),
            PCWSTR(wt.as_ptr()),
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as isize as *mut core::ffi::c_void)),
            Some(inst),
            None,
        )
    }
    .unwrap_or_default();
    if !ctrl.is_invalid() && !font.is_invalid() {
        unsafe {
            SendMessageW(
                ctrl,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
    ctrl
}

pub(super) unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { dialog_proc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

pub(super) unsafe fn dialog_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if notify != BN_CLICKED_CODE {
                return LRESULT(0);
            }
            match id {
                ID_REM_ADD => unsafe { handle_add_reminder(hwnd) },
                ID_REM_DEL => unsafe { handle_remove_reminder(hwnd) },
                ID_INST_NEW => {
                    let _ = ACTIVE.try_with(|slot| {
                        if let Ok(mut guard) = slot.try_borrow_mut()
                            && let Some(state) = guard.as_mut()
                        {
                            state.start_new_instance = true;
                        }
                    });
                }
                ID_INST_STOP => unsafe { handle_stop_instance(hwnd) },
                ID_SAVE => unsafe { handle_save(hwnd) },
                ID_CANCEL => {
                    let _ = ACTIVE.try_with(|slot| {
                        if let Ok(mut guard) = slot.try_borrow_mut()
                            && let Some(state) = guard.as_mut()
                        {
                            state.done = true;
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ACTIVE.try_with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut()
                    && let Some(state) = guard.as_mut()
                {
                    state.done = true;
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(super) unsafe fn read_text(hwnd: HWND, id: i32) -> String {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return String::new();
    };
    let len = unsafe { GetWindowTextLengthW(ctrl) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let got = unsafe { GetWindowTextW(ctrl, &mut buf) };
    String::from_utf16_lossy(&buf[..got as usize])
        .trim()
        .to_string()
}

pub(super) unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return false;
    };
    unsafe { SendMessageW(ctrl, BM_GETCHECK_MSG, None, None).0 as usize == BST_CHECKED_VAL }
}

pub(super) unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    let every = unsafe { read_text(hwnd, ID_REM_EVERY) }
        .parse::<u64>()
        .unwrap_or(0);
    if text.is_empty() || !(5..=1440).contains(&every) {
        return;
    }
    let window = unsafe { read_text(hwnd, ID_REM_WINDOW) };
    let (from, to) = match window.split_once('-') {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
            (Some(a.trim().to_string()), Some(b.trim().to_string()))
        }
        _ => (None, None),
    };
    let display = if let (Some(f), Some(t)) = (&from, &to) {
        format!("{text}  每 {every} 分钟  ({f}-{t})")
    } else {
        format!("{text}  每 {every} 分钟")
    };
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
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_TEXT) } {
        let empty = to_wide("");
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.reminders.push(ReminderSlot::Added(NewReminder {
                text,
                every_minutes: every,
                from,
                to,
            }));
        }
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
    unsafe {
        SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
    }
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut()
            && idx < state.reminders.len()
            && let ReminderSlot::Existing(existing_id) = state.reminders.remove(idx)
        {
            state.remove_reminder_ids.push(existing_id);
        }
    });
}

pub(super) unsafe fn handle_stop_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = ACTIVE
        .try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut()
                && let Some(state) = guard.as_mut()
                && idx < state.instance_ids.len()
            {
                let id = state.instance_ids.remove(idx);
                if !state.stop_instance_ids.contains(&id) {
                    state.stop_instance_ids.push(id);
                }
                return true;
            }
            false
        })
        .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        }
    }
}
