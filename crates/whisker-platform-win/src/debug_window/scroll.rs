//! 调试窗口的垂直滚动子视口：管理滚动条范围、滚轮与拖动滚动、下拉框展开保护以及固定底栏重排。

use std::{io, mem::size_of};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETDROPPEDSTATE, CreateWindowExW, DefWindowProcW, GetClientRect, GetParent, GetScrollInfo,
    GetWindowRect, MSG, MoveWindow, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP,
    SB_THUMBPOSITION, SB_THUMBTRACK, SB_TOP, SB_VERT, SCROLLBAR_COMMAND, SCROLLINFO, SIF_ALL,
    SIF_PAGE, SIF_POS, SIF_RANGE, SW_INVALIDATE, SW_SCROLLCHILDREN, ScrollWindowEx, SendMessageW,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_DRAWITEM, WM_ERASEBKGND, WM_MOUSEWHEEL, WM_PAINT, WM_VSCROLL, WNDCLASS_STYLES, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_CONTROLPARENT, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{to_io, to_wide, ui::scale_dpi};

use super::{CONTENT_H_LOGICAL, CtrlSet, DEBUG_WIN, FOOTER_H_LOGICAL, LOG_H_LOGICAL, paint};

const SCROLL_CLASS: &str = "VooCatDebugScrollPane";
const LINE_STEP_LOGICAL: i32 = 28;
const WHEEL_DELTA_UNITS: i64 = 120;

struct LayoutParams {
    client_w: i32,
    pane_h: i32,
    content_h: i32,
    dpi: i32,
    old_pos: i32,
    new_pos: i32,
}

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

fn set_wheel_rem(rem: i32) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.wheel_rem = rem;
        }
    });
}

/// 在主消息泵分发前按光标命中拦截调试窗滚轮：悬停在 `log_edit` 时交给日志框，否则滚外层视口。
pub(super) unsafe fn intercept_wheel(host: HWND, msg: &mut MSG) -> bool {
    if !super::is_debug_window(msg.hwnd) || !cursor_in_window(host, msg.lParam) {
        return false;
    }
    let handles = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.ctrls.pass_mode, w.ctrls.log_edit))
        })
        .ok()
        .flatten();
    let Some((pass_mode, log_edit)) = handles else {
        return false;
    };
    if unsafe { is_combo_dropped(pass_mode) } {
        return false;
    }
    if cursor_in_window(log_edit, msg.lParam) {
        msg.hwnd = log_edit;
        return false;
    }
    unsafe { handle_wheel(msg.wParam, msg.lParam) }
}

/// 响应鼠标滚轮；下拉列表展开或光标悬停在日志框内时返回 `false` 交给默认过程处理。
pub(super) unsafe fn handle_wheel(wparam: WPARAM, lparam: LPARAM) -> bool {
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
                w.wheel_rem,
            ))
        })
        .ok()
        .flatten();
    let Some((pane, pass_mode, log_edit, dpi, old_pos, old_rem)) = state else {
        return false;
    };
    if pane.is_invalid()
        || unsafe { is_combo_dropped(pass_mode) }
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

unsafe fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

unsafe fn apply_layout(p: &LayoutParams, ctrls: &CtrlSet) {
    let dpi = p.dpi;
    let log_h = scale_dpi(LOG_H_LOGICAL, dpi);
    let footer_h = scale_dpi(FOOTER_H_LOGICAL, dpi);
    let margin = scale_dpi(12, dpi);
    let gap = scale_dpi(10, dpi);
    let log_top = p.pane_h + scale_dpi(5, dpi);
    let log_btn_w = scale_dpi(70, dpi);
    let log_btn_h = scale_dpi(22, dpi);
    let log_btn_gap = scale_dpi(6, dpi);
    let log_copy_x = (p.client_w - margin - log_btn_w).max(margin);
    let log_clear_x = (log_copy_x - log_btn_gap - log_btn_w).max(margin);
    let log_hdr_w = (log_clear_x - gap - margin).max(60);
    // 日志输入框嵌在 `paint_host` 绘制的圆角描边框内（四周留白避开圆角边线）。
    let footer_top = p.pane_h + log_h;
    let log_frame_y = p.pane_h + scale_dpi(31, dpi);
    let log_frame_h = (footer_top - log_frame_y - scale_dpi(6, dpi)).max(24);
    let pad_x = scale_dpi(5, dpi);
    let pad_y = scale_dpi(4, dpi);
    let log_edit_x = margin + pad_x;
    let log_edit_w = (p.client_w - margin * 2 - pad_x * 2).max(40);
    let log_edit_y = log_frame_y + pad_y;
    let log_edit_h = (log_frame_h - pad_y * 2).max(16);

    let btn_h = scale_dpi(28, dpi);
    let btn_y = footer_top + (footer_h - btn_h) / 2;
    let clear_w = scale_dpi(112, dpi);
    let apply_w = scale_dpi(94, dpi);
    let apply_x = (p.client_w - margin - apply_w).max(margin);
    let clear_x = (apply_x - gap - clear_w).max(margin);
    let fb_h = scale_dpi(20, dpi);
    let fb_y = footer_top + (footer_h - fb_h) / 2;
    let fb_w = (clear_x - gap - margin).max(40);
    unsafe {
        if !ctrls.scroll_pane.is_invalid() {
            let _ = MoveWindow(ctrls.scroll_pane, 0, 0, p.client_w, p.pane_h, true);
            let si = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: p.content_h.saturating_sub(1),
                nPage: p.pane_h as u32,
                nPos: p.new_pos,
                nTrackPos: 0,
            };
            SetScrollInfo(ctrls.scroll_pane, SB_VERT, &si, true);
            if p.new_pos != p.old_pos {
                let _ = ScrollWindowEx(
                    ctrls.scroll_pane,
                    0,
                    p.old_pos - p.new_pos,
                    None,
                    None,
                    None,
                    None,
                    SW_SCROLLCHILDREN | SW_INVALIDATE,
                );
            }
            let _ = InvalidateRect(Some(ctrls.scroll_pane), None, false);
        }
        let place = |h: HWND, x, y, w, bh| {
            if !h.is_invalid() {
                let _ = MoveWindow(h, x, y, w, bh, true);
            }
        };
        place(ctrls.log_hdr, margin, log_top, log_hdr_w, log_btn_h);
        place(
            ctrls.btn_log_clear,
            log_clear_x,
            log_top,
            log_btn_w,
            log_btn_h,
        );
        place(
            ctrls.btn_log_copy,
            log_copy_x,
            log_top,
            log_btn_w,
            log_btn_h,
        );
        place(
            ctrls.log_edit,
            log_edit_x,
            log_edit_y,
            log_edit_w,
            log_edit_h,
        );
        place(ctrls.feedback, margin, fb_y, fb_w, fb_h);
        place(ctrls.btn_clear, clear_x, btn_y, clear_w, btn_h);
        place(ctrls.btn_apply, apply_x, btn_y, apply_w, btn_h);
    }
}

pub(super) unsafe fn set_scroll_pos(pane: HWND, target: i32) {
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
    let max_pos = (content_h - pane_h).max(0);
    let new_pos = target.clamp(0, max_pos);
    if new_pos == old_pos {
        set_wheel_rem(0);
        return;
    }
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.scroll_pos = new_pos;
            if new_pos == 0 || new_pos == max_pos {
                w.wheel_rem = 0;
            }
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
            SW_SCROLLCHILDREN | SW_INVALIDATE,
        );
        // `SW_INVALIDATE` 已仅失效新露出的条带，且 `paint_pane` 按 `ps.rcPaint` 裁剪 `BitBlt`，无需整区重绘。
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
    set_wheel_rem(0);
    unsafe { set_scroll_pos(pane, target) };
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
