//! 调试窗口的垂直滚动子视口：管理滚动条范围、滚轮与拖动滚动、下拉框展开保护以及固定底栏重排。

use std::{io, mem::size_of};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, HBRUSH, UpdateWindow};
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETDROPPEDSTATE, CreateWindowExW, DefWindowProcW, GetClientRect, GetParent, GetScrollInfo,
    MoveWindow, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP, SB_THUMBPOSITION,
    SB_THUMBTRACK, SB_TOP, SB_VERT, SCROLLBAR_COMMAND, SCROLLINFO, SIF_ALL, SIF_PAGE, SIF_POS,
    SIF_RANGE, SW_ERASE, SW_INVALIDATE, SW_SCROLLCHILDREN, ScrollWindowEx, SendMessageW,
    WM_COMMAND, WM_MOUSEWHEEL, WM_VSCROLL, WNDCLASS_STYLES, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_CONTROLPARENT, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

use super::{CONTENT_H_LOGICAL, CtrlSet, DEBUG_WIN, FOOTER_H_LOGICAL, LOG_H_LOGICAL, scale_dpi};

const SCROLL_CLASS: &str = "VooCatDebugScrollPane";
const LINE_STEP_LOGICAL: i32 = 28;

/// 注册并创建承载三栏控件的垂直滚动子视口（带 `WS_EX_CONTROLPARENT` 以保持 Tab/Enter/Esc 导航）。
pub(super) unsafe fn register_and_create_pane(parent: HWND, inst: HINSTANCE) -> io::Result<HWND> {
    let class = to_wide(SCROLL_CLASS);
    let bg = HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut core::ffi::c_void);
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(pane_wndproc),
            bg,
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
    unsafe {
        apply_layout(
            client_w, client_h, pane_h, content_h, &ctrls, dpi, old_pos, new_pos,
        );
    }
}

/// 建窗尚未写入 `DEBUG_WIN` 时执行初始布局（假设初始滚动偏移为 0）。
pub(super) unsafe fn init_layout(hwnd: HWND, ctrls: &CtrlSet, dpi: i32) {
    let (client_w, client_h) = unsafe { client_size(hwnd) };
    let pane_h = (client_h - scale_dpi(FOOTER_H_LOGICAL + LOG_H_LOGICAL, dpi)).max(1);
    let content_h = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    unsafe {
        apply_layout(client_w, client_h, pane_h, content_h, ctrls, dpi, 0, 0);
    }
}

/// 响应鼠标滚轮；若下拉列表正展开则返回 `false` 交给默认过程处理。
pub(super) unsafe fn handle_wheel(wparam: WPARAM) -> bool {
    let state = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((
                w.ctrls.scroll_pane,
                w.ctrls.pass_mode,
                w.ctrls.log_edit,
                w.dpi,
                w.scroll_pos,
            ))
        })
        .ok()
        .flatten();
    let Some((pane, pass_mode, log_edit, dpi, old_pos)) = state else {
        return false;
    };
    if pane.is_invalid()
        || unsafe { is_combo_dropped(pass_mode) }
        || (!log_edit.is_invalid() && unsafe { super::GetFocus() == log_edit })
    {
        return false;
    }
    let delta = ((wparam.0 >> 16) as u16) as i16 as i32;
    if delta == 0 {
        return true;
    }
    let line = scale_dpi(LINE_STEP_LOGICAL, dpi).max(1);
    let mut step = -delta * 3 * line / 120;
    if step == 0 {
        step = if delta > 0 { -1 } else { 1 };
    }
    unsafe { set_scroll_pos(pane, old_pos.saturating_add(step)) };
    true
}

unsafe fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

#[allow(clippy::too_many_arguments)]
unsafe fn apply_layout(
    client_w: i32,
    _client_h: i32,
    pane_h: i32,
    content_h: i32,
    ctrls: &CtrlSet,
    dpi: i32,
    old_pos: i32,
    new_pos: i32,
) {
    let log_h = scale_dpi(LOG_H_LOGICAL, dpi);
    let footer_h = scale_dpi(FOOTER_H_LOGICAL, dpi);
    let margin = scale_dpi(12, dpi);
    let gap = scale_dpi(10, dpi);
    let full_w = (client_w - margin * 2).max(80);
    let log_top = pane_h + scale_dpi(4, dpi);
    let log_btn_w = scale_dpi(68, dpi);
    let log_btn_h = scale_dpi(22, dpi);
    let log_btn_gap = scale_dpi(6, dpi);
    let log_copy_x = (client_w - margin - log_btn_w).max(margin);
    let log_clear_x = (log_copy_x - log_btn_gap - log_btn_w).max(margin);
    let log_hdr_w = (log_clear_x - gap - margin).max(60);
    let log_edit_y = log_top + log_btn_h + scale_dpi(4, dpi);
    let log_edit_h = (pane_h + log_h - log_edit_y - scale_dpi(4, dpi)).max(24);
    let footer_top = pane_h + log_h;
    let btn_h = scale_dpi(28, dpi);
    let btn_y = footer_top + (footer_h - btn_h) / 2;
    let clear_w = scale_dpi(112, dpi);
    let apply_w = scale_dpi(94, dpi);
    let apply_x = (client_w - margin - apply_w).max(margin);
    let clear_x = (apply_x - gap - clear_w).max(margin);
    let fb_h = scale_dpi(20, dpi);
    let fb_y = footer_top + (footer_h - fb_h) / 2;
    let fb_w = (clear_x - gap - margin).max(40);
    unsafe {
        if !ctrls.scroll_pane.is_invalid() {
            let _ = MoveWindow(ctrls.scroll_pane, 0, 0, client_w, pane_h, true);
            let si = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: content_h.saturating_sub(1),
                nPage: pane_h as u32,
                nPos: new_pos,
                nTrackPos: 0,
            };
            SetScrollInfo(ctrls.scroll_pane, SB_VERT, &si, true);
            if new_pos != old_pos {
                let _ = ScrollWindowEx(
                    ctrls.scroll_pane,
                    0,
                    old_pos - new_pos,
                    None,
                    None,
                    None,
                    None,
                    SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE,
                );
                let _ = UpdateWindow(ctrls.scroll_pane);
            }
        }
        if !ctrls.log_hdr.is_invalid() {
            let _ = MoveWindow(ctrls.log_hdr, margin, log_top, log_hdr_w, log_btn_h, true);
        }
        if !ctrls.btn_log_clear.is_invalid() {
            let _ = MoveWindow(
                ctrls.btn_log_clear,
                log_clear_x,
                log_top,
                log_btn_w,
                log_btn_h,
                true,
            );
        }
        if !ctrls.btn_log_copy.is_invalid() {
            let _ = MoveWindow(
                ctrls.btn_log_copy,
                log_copy_x,
                log_top,
                log_btn_w,
                log_btn_h,
                true,
            );
        }
        if !ctrls.log_edit.is_invalid() {
            let _ = MoveWindow(ctrls.log_edit, margin, log_edit_y, full_w, log_edit_h, true);
        }
        if !ctrls.feedback.is_invalid() {
            let _ = MoveWindow(ctrls.feedback, margin, fb_y, fb_w, fb_h, true);
        }
        if !ctrls.btn_clear.is_invalid() {
            let _ = MoveWindow(ctrls.btn_clear, clear_x, btn_y, clear_w, btn_h, true);
        }
        if !ctrls.btn_apply.is_invalid() {
            let _ = MoveWindow(ctrls.btn_apply, apply_x, btn_y, apply_w, btn_h, true);
        }
    }
}

unsafe fn set_scroll_pos(pane: HWND, target: i32) {
    let state = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.dpi, w.scroll_pos))
        })
        .ok()
        .flatten();
    let Some((dpi, old_pos)) = state else {
        return;
    };
    let (_, pane_h) = unsafe { client_size(pane) };
    let content_h = scale_dpi(CONTENT_H_LOGICAL, dpi).max(1);
    let max_scroll = (content_h - pane_h).max(0);
    let new_pos = target.clamp(0, max_scroll);
    if new_pos == old_pos {
        return;
    }
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll_pos = new_pos;
        }
    });
    let si = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_POS,
        nMin: 0,
        nMax: 0,
        nPage: 0,
        nPos: new_pos,
        nTrackPos: 0,
    };
    unsafe {
        SetScrollInfo(pane, SB_VERT, &si, true);
        let _ = ScrollWindowEx(
            pane,
            0,
            old_pos - new_pos,
            None,
            None,
            None,
            None,
            SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE,
        );
        let _ = UpdateWindow(pane);
    }
}

unsafe fn handle_vscroll(pane: HWND, wparam: WPARAM) {
    let state = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.dpi, w.scroll_pos))
        })
        .ok()
        .flatten();
    let Some((dpi, old_pos)) = state else {
        return;
    };
    let (_, pane_h) = unsafe { client_size(pane) };
    let line = scale_dpi(LINE_STEP_LOGICAL, dpi).max(1);
    let cmd = SCROLLBAR_COMMAND((wparam.0 & 0xFFFF) as i32);
    let target = match cmd {
        SB_LINEUP => old_pos.saturating_sub(line),
        SB_LINEDOWN => old_pos.saturating_add(line),
        SB_PAGEUP => old_pos.saturating_sub(pane_h),
        SB_PAGEDOWN => old_pos.saturating_add(pane_h),
        SB_TOP => 0,
        SB_BOTTOM => i32::MAX,
        SB_THUMBTRACK | SB_THUMBPOSITION => {
            let mut si = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_ALL,
                ..Default::default()
            };
            if unsafe { GetScrollInfo(pane, SB_VERT, &mut si) }.is_ok() {
                si.nTrackPos
            } else {
                old_pos
            }
        }
        _ => return,
    };
    unsafe { set_scroll_pos(pane, target) };
}

unsafe extern "system" fn pane_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| match msg {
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
            if unsafe { handle_wheel(wparam) } {
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    })
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
