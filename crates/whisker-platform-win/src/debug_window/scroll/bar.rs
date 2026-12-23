//! 调试窗口垂直滚动条位置更新与 `WM_VSCROLL` 委托。

use windows::Win32::Foundation::{HWND, WPARAM};

use crate::ui::{
    scale_dpi,
    scroll_pane::{handle_vscroll as pane_handle_vscroll, scroll_to},
};

use super::{CONTENT_H_LOGICAL, DEBUG_WIN};

pub(in crate::debug_window) unsafe fn set_scroll_pos(pane: HWND, target: i32) {
    let ctx = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.dpi, w.scroll))
        })
        .ok()
        .flatten();
    let Some((dpi, mut state)) = ctx else {
        return;
    };
    state.content_h_px = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    unsafe { scroll_to(pane, &mut state, target) };
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll = state;
        }
    });
}

pub(super) unsafe fn handle_vscroll(pane: HWND, wparam: WPARAM) {
    let ctx = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.dpi, w.scroll))
        })
        .ok()
        .flatten();
    let Some((dpi, mut state)) = ctx else {
        return;
    };
    state.content_h_px = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    unsafe { pane_handle_vscroll(pane, &mut state, dpi, wparam) };
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll = state;
        }
    });
}
