//! 调试窗口的垂直滚动子视口：复用通用 `ui::scroll_pane`，管理下拉框展开保护以及固定底栏重排。
//!
//! 子模块导航：滚动条更新 `bar`，视口布局重排 `layout`，滚轮拦截与命中判断 `wheel`。

use std::io;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETDROPPEDSTATE, GetParent, SendMessageW, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND, WM_MOUSEWHEEL, WM_PAINT,
    WM_VSCROLL,
};

use crate::ui::{
    scale_dpi,
    scroll_pane::{client_size, create_scroll_pane, max_scroll as pane_max_scroll},
};

use super::{CONTENT_H_LOGICAL, CtrlSet, DEBUG_WIN, FOOTER_H_LOGICAL, LOG_H_LOGICAL, paint};

mod bar;
mod layout;
mod wheel;
use bar::handle_vscroll;
pub(super) use bar::set_scroll_pos;
use layout::{LayoutParams, apply_layout};
pub(super) use wheel::{handle_wheel, intercept_wheel};

/// 创建承载三栏控件的垂直滚动子视口（复用公共 `VooCatScrollPane` 类）。
pub(super) unsafe fn register_and_create_pane(parent: HWND, inst: HINSTANCE) -> io::Result<HWND> {
    unsafe { create_scroll_pane(parent, inst, pane_handler) }
}

/// 判断组合框下拉列表是否处于展开状态（展开时跳过滚轮与快照同步）。
pub(super) unsafe fn is_combo_dropped(combo: HWND) -> bool {
    if combo.is_invalid() {
        return false;
    }
    unsafe { SendMessageW(combo, CB_GETDROPPEDSTATE, Some(WPARAM(0)), Some(LPARAM(0))).0 != 0 }
}

/// 返回滚动视口当前最大可滚动像素距离。
pub(super) unsafe fn max_scroll(pane: HWND, dpi: i32) -> i32 {
    unsafe { pane_max_scroll(pane, scale_dpi(CONTENT_H_LOGICAL, dpi).max(1)) }
}

/// 按当前主窗口客户区重排滚动子视口与固定底栏，并夹紧滚动偏移量。
pub(super) unsafe fn sync_layout(hwnd: HWND) {
    let state = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.ctrls, w.dpi, w.scroll))
        })
        .ok()
        .flatten();
    let Some((ctrls, dpi, mut scroll_state)) = state else {
        return;
    };
    let (client_w, client_h) = unsafe { client_size(hwnd) };
    let pane_h = (client_h - scale_dpi(FOOTER_H_LOGICAL + LOG_H_LOGICAL, dpi)).max(1);
    let content_h = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    let p = LayoutParams {
        client_w,
        pane_h,
        content_h,
        dpi,
    };
    unsafe {
        apply_layout(&p, &ctrls, &mut scroll_state);
    }
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll = scroll_state;
        }
    });
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// 建窗或 DPI 重建后执行初始布局（假设初始滚动偏移为 0）。
pub(super) unsafe fn init_layout(hwnd: HWND, ctrls: &CtrlSet, dpi: i32) {
    let (client_w, client_h) = unsafe { client_size(hwnd) };
    let pane_h = (client_h - scale_dpi(FOOTER_H_LOGICAL + LOG_H_LOGICAL, dpi)).max(1);
    let content_h = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    let p = LayoutParams {
        client_w,
        pane_h,
        content_h,
        dpi,
    };
    let mut scroll_state = crate::ui::scroll_pane::ScrollState::default();
    unsafe { apply_layout(&p, ctrls, &mut scroll_state) };
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll = scroll_state;
        }
    });
}

unsafe fn pane_handler(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            unsafe { paint::paint_pane(hwnd) };
            Some(LRESULT(0))
        }
        WM_DRAWITEM => unsafe { paint::handle_draw_item(lparam.0) },
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => unsafe {
            paint::handle_ctlcolor(msg, wparam.0, lparam.0, true)
        },
        WM_COMMAND => unsafe {
            if let Ok(parent) = GetParent(hwnd) {
                Some(SendMessageW(parent, msg, Some(wparam), Some(lparam)))
            } else {
                Some(LRESULT(0))
            }
        },
        WM_VSCROLL => {
            unsafe { handle_vscroll(hwnd, wparam) };
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            if unsafe { handle_wheel(wparam, lparam) } {
                Some(LRESULT(0))
            } else {
                None
            }
        }
        _ => None,
    }
}
