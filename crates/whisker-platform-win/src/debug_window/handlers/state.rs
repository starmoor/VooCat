//! 调试窗口的隐藏重置、快照读取、脏标记追踪与编辑框焦点环联动。

use whisker_platform::debug::DebugSnapshot;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

use super::super::{
    CtrlSet, DEBUG_WIN, ID_LOG_EDIT, NUM_DIRECT, NUM_EDITS, bio_card::NUM_BIO_EDITS, paint,
};

pub(super) unsafe fn hide_window(hwnd: HWND) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            win.visible = false;
            win.dirty = [false; NUM_EDITS];
            win.bio_dirty = [false; NUM_BIO_EDITS];
            win.scroll.reset_wheel();
            win.pane_cache = None;
        }
    });
    // SAFETY: 释放 DEBUG_WIN 借用后再隐藏窗口。
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub(super) fn snapshot_ctx() -> Option<(CtrlSet, Option<DebugSnapshot>, [bool; NUM_EDITS])> {
    DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let win = g.as_ref()?;
            Some((win.ctrls, win.snapshot.clone(), win.dirty))
        })
        .ok()
        .flatten()
}

pub(super) fn set_dirty(idx: usize, val: bool) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
            && idx < NUM_EDITS
        {
            win.dirty[idx] = val;
        }
    });
}

pub(super) fn set_bio_dirty(idx: usize, val: bool) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
            && idx < NUM_BIO_EDITS
        {
            win.bio_dirty[idx] = val;
        }
    });
}

pub(super) fn clear_all_dirty() {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            win.dirty = [false; NUM_EDITS];
        }
    });
}

pub(super) fn clear_override_dirty() {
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

pub(super) fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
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
