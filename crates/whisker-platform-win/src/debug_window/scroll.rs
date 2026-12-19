//! 调试窗口的垂直滚动子视口：管理滚动条范围、滚轮与拖动滚动、下拉框展开保护以及固定底栏重排。
//!
//! 子模块导航：滚动条更新 `bar`，视口布局重排 `layout`，滚轮拦截与余数累加 `wheel`。

use std::io;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETDROPPEDSTATE, CreateWindowExW, DefWindowProcW, GetClientRect, GetParent, SendMessageW,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_DRAWITEM, WM_ERASEBKGND, WM_MOUSEWHEEL, WM_PAINT, WM_VSCROLL, WNDCLASS_STYLES, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_CONTROLPARENT, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{to_io, to_wide, ui::scale_dpi};

use super::{CONTENT_H_LOGICAL, CtrlSet, DEBUG_WIN, FOOTER_H_LOGICAL, LOG_H_LOGICAL, paint};

const SCROLL_CLASS: &str = "VooCatDebugScrollPane";
const LINE_STEP_LOGICAL: i32 = 28;

mod bar;
mod layout;
mod wheel;
use bar::handle_vscroll;
pub(super) use bar::set_scroll_pos;
use layout::{LayoutParams, apply_layout};
use wheel::set_wheel_rem;
pub(super) use wheel::{handle_wheel, intercept_wheel};

/// 注册并创建承载三栏控件的垂直滚动子视口（带 `WS_EX_CONTROLPARENT` 以保持 Tab/Enter/Esc 导航）。
pub(super) unsafe fn register_and_create_pane(parent: HWND, inst: HINSTANCE) -> io::Result<HWND> {
    let class = to_wide(SCROLL_CLASS);
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(pane_wndproc),
            HBRUSH::default(),
        )?;
        CreateWindowExW(
            WS_EX_CONTROLPARENT,
            PCWSTR(class.as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            Some(inst),
            None,
        )
        .map_err(to_io)
    }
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
    if pane.is_invalid() {
        return 0;
    }
    let (_, pane_h) = unsafe { client_size(pane) };
    (scale_dpi(CONTENT_H_LOGICAL, dpi) - pane_h).max(0)
}

/// 按当前主窗口客户区重排滚动子视口与固定底栏，并夹紧滚动偏移量。
pub(super) unsafe fn sync_layout(hwnd: HWND) {
    let state = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.ctrls, w.dpi, w.scroll_pos))
        })
        .ok()
        .flatten();
    let Some((ctrls, dpi, old_pos)) = state else {
        return;
    };
    let (client_w, client_h) = unsafe { client_size(hwnd) };
    let pane_h = (client_h - scale_dpi(FOOTER_H_LOGICAL + LOG_H_LOGICAL, dpi)).max(1);
    let content_h = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    let new_pos = old_pos.clamp(0, (content_h - pane_h).max(0));
    if new_pos != old_pos {
        let _ = DEBUG_WIN.try_with(|slot| {
            if let Ok(mut g) = slot.try_borrow_mut()
                && let Some(w) = g.as_mut()
            {
                w.scroll_pos = new_pos;
            }
        });
    }
    let p = LayoutParams {
        client_w,
        pane_h,
        content_h,
        dpi,
        old_pos,
        new_pos,
    };
    unsafe {
        apply_layout(&p, &ctrls);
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
        old_pos: 0,
        new_pos: 0,
    };
    unsafe { apply_layout(&p, ctrls) };
}

unsafe fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

unsafe extern "system" fn pane_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint::paint_pane(hwnd) };
            LRESULT(0)
        }
        WM_DRAWITEM => unsafe { paint::handle_draw_item(lparam.0) }
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            unsafe { paint::handle_ctlcolor(msg, wparam.0, lparam.0, true) }
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_COMMAND => unsafe {
            if let Ok(parent) = GetParent(hwnd) {
                SendMessageW(parent, msg, Some(wparam), Some(lparam))
            } else {
                LRESULT(0)
            }
        },
        WM_VSCROLL => {
            unsafe { handle_vscroll(hwnd, wparam) };
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if unsafe { handle_wheel(wparam, lparam) } {
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    })
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
