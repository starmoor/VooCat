//! 调试窗口的对外控制入口：可见性切换、快照刷新、指令取出、前景过滤与退出销毁。

use std::{io, sync::atomic::Ordering};

use whisker_platform::debug::{DebugAction, DebugSnapshot};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GetAncestor, IsDialogMessageW, IsWindow, IsWindowVisible, MSG, SW_HIDE,
    SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, WM_MOUSEWHEEL,
};

use super::{
    ACTIONS, DEBUG_HWND, DEBUG_WIN, NUM_EDITS, bio_card::NUM_BIO_EDITS, layout, lifecycle, scroll,
};

/// 判断给定窗口是否属于调试窗口或其子控件，用于前景应用监控过滤。
pub fn is_debug_window(hwnd: HWND) -> bool {
    let raw = DEBUG_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 供主消息泵转发 Tab、Enter 与 Esc 对话框导航（仅在窗口可见时拦截）。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = DEBUG_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: 先确认句柄有效且可见，优先按光标位置路由滚轮，再转发对话框导航消息。
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if msg.message == WM_MOUSEWHEEL {
            return scroll::intercept_wheel(hwnd, msg);
        }
        IsDialogMessageW(hwnd, msg).as_bool()
    }
}

/// 切换调试窗口显示状态；首次打开延迟建窗，关闭时仅隐藏并清空未提交脏标记。
pub fn toggle() -> io::Result<()> {
    let existing = DEBUG_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(win) = guard.as_mut() {
            // SAFETY: IsWindow 可安全检查任意 HWND 有效性。
            if unsafe { IsWindow(Some(win.hwnd)).as_bool() } {
                win.visible = !win.visible;
                if !win.visible {
                    win.dirty = [false; NUM_EDITS];
                    win.bio_dirty = [false; NUM_BIO_EDITS];
                    win.scroll.reset_wheel();
                    win.pane_cache = None;
                }
                return Some((win.hwnd, win.visible));
            }
            win.hwnd = HWND::default();
            DEBUG_HWND.store(0, Ordering::Relaxed);
            *guard = None;
        }
        None
    });

    if let Some((hwnd, visible)) = existing {
        // SAFETY: 释放 RefCell 借用后再调用 ShowWindow/SetForegroundWindow。
        unsafe {
            if visible {
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        return Ok(());
    }

    let win = lifecycle::create_window()?;
    let hwnd = win.hwnd;
    DEBUG_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    DEBUG_WIN.with(|slot| *slot.borrow_mut() = Some(win));
    // SAFETY: 先保存 thread_local 与原子句柄再显示，避免同步消息重入。
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// 当前调试窗口是否正在显示。
pub fn is_open() -> bool {
    DEBUG_WIN
        .try_with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|w| w.visible))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// 仅在调试窗口显示时刷新快照，跳过当前获得焦点或已被用户修改但未应用的输入框。
pub fn update(snap: &DebugSnapshot) {
    let plan = DEBUG_WIN
        .try_with(|slot| {
            let mut guard = slot.try_borrow_mut().ok()?;
            let win = guard.as_mut()?;
            win.snapshot = Some(snap.clone());
            if !win.visible {
                return None;
            }
            let next_seq = snap.feedback.as_ref().map(|(s, _)| *s);
            let update_feedback = next_seq != win.last_feedback_seq;
            if update_feedback {
                win.last_feedback_seq = next_seq;
            }
            let update_log = Some(snap.log.0) != win.last_log_seq;
            if update_log {
                win.last_log_seq = Some(snap.log.0);
            }
            Some((
                win.ctrls,
                win.dirty,
                win.bio_dirty,
                update_feedback,
                update_log,
            ))
        })
        .ok()
        .flatten();
    let Some((ctrls, dirty, bio_dirty, update_feedback, update_log)) = plan else {
        return;
    };
    // SAFETY: DEBUG_WIN 借用已释放，SYNCING 保护可阻止同步 EN_CHANGE 误标脏位。
    unsafe {
        let focused = GetFocus();
        layout::sync_controls(
            &ctrls,
            snap,
            &dirty,
            &bio_dirty,
            focused,
            update_feedback,
            update_log,
        );
    }
}

/// 取走用户在调试窗口里产生的所有编辑与动作触发指令。
pub fn drain_actions() -> Vec<DebugAction> {
    ACTIONS
        .try_with(|q| {
            q.try_borrow_mut()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// 退出前释放调试窗口与 GDI 字体资源。
pub fn destroy() {
    let win = DEBUG_WIN
        .try_with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.take()))
        .ok()
        .flatten();
    DEBUG_HWND.store(0, Ordering::Relaxed);
    drop(win);
}
