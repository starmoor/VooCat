//! 通用原生 Win32 垂直滚动子视口：统一管理滚动条范围、高精度滚轮余数累加、子控件同步平移与离屏 DIB 背景缓存。
//! 子模块导航：离屏静态背景缓存与焦点环局部叠加 `cache`。

use std::{ffi::c_void, io, mem::size_of};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetClientRect, GetScrollInfo,
    GetWindowLongPtrW, GetWindowRect, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP,
    SB_THUMBPOSITION, SB_THUMBTRACK, SB_TOP, SB_VERT, SCROLLBAR_COMMAND, SCROLLINFO, SIF_ALL,
    SIF_PAGE, SIF_POS, SIF_RANGE, SW_INVALIDATE, SW_SCROLLCHILDREN, ScrollWindowEx,
    SetWindowLongPtrW, WM_VSCROLL, WNDCLASS_STYLES, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CONTROLPARENT,
    WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{to_io, to_wide, ui::scale_dpi};

mod cache;
pub(crate) use cache::{OffscreenBgCache, paint_focus_ring_overlay};

/// 全部使用本组件的滚动子视口共享的 Win32 窗口类名（供 `ui::theme` 自动套用深色滚动条主题）。
pub(crate) const SCROLL_PANE_CLASS: &str = "VooCatScrollPane";

const DEFAULT_LINE_STEP_LOGICAL: i32 = 28;
const WHEEL_DELTA_UNITS: i64 = 120;

/// 滚动子视口的宿主消息回调：返回 `Some(LRESULT)` 表示已处理，`None` 走 `DefWindowProcW`。
pub(crate) type PaneProc = unsafe fn(HWND, u32, WPARAM, LPARAM) -> Option<LRESULT>;

/// 滚动子视口的可变状态（由宿主窗口结构体内嵌持有）。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ScrollState {
    pub(crate) scroll_pos: i32,
    pub(crate) wheel_rem: i32,
    pub(crate) content_h_px: i32,
}

impl ScrollState {
    pub(crate) fn reset_wheel(&mut self) {
        self.wheel_rem = 0;
    }
}

/// 注册共享窗口类并创建垂直滚动子视口（带 `WS_EX_CONTROLPARENT` 以保持 Tab/Enter/Esc 导航）。
pub(crate) unsafe fn create_scroll_pane(
    parent: HWND,
    inst: HINSTANCE,
    handler: PaneProc,
) -> io::Result<HWND> {
    let class = to_wide(SCROLL_PANE_CLASS);
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(dispatch_wndproc),
            HBRUSH::default(),
        )?;
        let pane = CreateWindowExW(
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
        .map_err(to_io)?;
        let fn_ptr = handler as *const () as isize;
        let _ = SetWindowLongPtrW(pane, GWLP_USERDATA, fn_ptr);
        Ok(pane)
    }
}

/// 查询窗口客户区物理像素尺寸（下限为 `1×1`）。
pub(crate) unsafe fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

/// 判断 `WM_MOUSEWHEEL` 携带的屏幕坐标 `lparam` 是否落在指定窗口矩形内。
pub(crate) fn cursor_in_window(hwnd: HWND, lparam: LPARAM) -> bool {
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

/// 累加高分辨率/远程滚轮的亚像素余数：不足 1px 返回 `0` 不触发重绘，方向反转时清零余数。
pub(crate) fn accumulate_wheel_step(rem: i32, delta: i32, line: i32) -> (i32, i32) {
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

/// 返回视口当前最大可滚动像素距离。
pub(crate) unsafe fn max_scroll(pane: HWND, content_h_px: i32) -> i32 {
    if pane.is_invalid() {
        return 0;
    }
    let (_, pane_h) = unsafe { client_size(pane) };
    (content_h_px - pane_h).max(0)
}

/// 更新垂直滚动条范围与页大小，自动夹紧滚动偏移并在需要时同步平移子控件。
/// 当 `content_h_px <= pane_h` 时，`nPage >= nMax + 1`，Win32 自动隐藏垂直滚动条。
pub(crate) unsafe fn sync_scroll_bar(
    pane: HWND,
    state: &mut ScrollState,
    content_h_px: i32,
    redraw: bool,
) {
    if pane.is_invalid() {
        return;
    }
    let (_, pane_h) = unsafe { client_size(pane) };
    let content_h = content_h_px.max(1);
    state.content_h_px = content_h;
    let old_pos = state.scroll_pos;
    let max_pos = (content_h - pane_h).max(0);
    let new_pos = old_pos.clamp(0, max_pos);
    state.scroll_pos = new_pos;
    if new_pos == 0 || new_pos == max_pos {
        state.wheel_rem = 0;
    }

    let si = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
        nMin: 0,
        nMax: content_h.saturating_sub(1),
        nPage: pane_h as u32,
        nPos: new_pos,
        nTrackPos: 0,
    };
    unsafe {
        SetScrollInfo(pane, SB_VERT, &si, true);
        if new_pos != old_pos {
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
        }
        if redraw {
            let _ = InvalidateRect(Some(pane), None, false);
        }
    }
}

/// 将视口滚动到指定物理像素位置（自动夹紧范围，并用 `ScrollWindowEx` 增量搬移像素与子控件）。
pub(crate) unsafe fn scroll_to(pane: HWND, state: &mut ScrollState, target: i32) {
    if pane.is_invalid() {
        return;
    }
    let old_pos = state.scroll_pos;
    let max_pos = unsafe { max_scroll(pane, state.content_h_px) };
    let new_pos = target.clamp(0, max_pos);
    if new_pos == old_pos {
        state.wheel_rem = 0;
        return;
    }
    state.scroll_pos = new_pos;
    if new_pos == 0 || new_pos == max_pos {
        state.wheel_rem = 0;
    }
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
    }
}

/// 处理标准 `WM_VSCROLL` 滚动条点击/拖动消息。
pub(crate) unsafe fn handle_vscroll(pane: HWND, state: &mut ScrollState, dpi: i32, wparam: WPARAM) {
    let (_, pane_h) = unsafe { client_size(pane) };
    let line = scale_dpi(DEFAULT_LINE_STEP_LOGICAL, dpi).max(1);
    let old_pos = state.scroll_pos;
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
    state.wheel_rem = 0;
    unsafe { scroll_to(pane, state, target) };
}

/// 处理 `WM_MOUSEWHEEL` 滚轮步进；当视口可滚动时消耗事件并返回 `true`。
pub(crate) unsafe fn handle_wheel_step(
    pane: HWND,
    state: &mut ScrollState,
    dpi: i32,
    wparam: WPARAM,
) -> bool {
    if pane.is_invalid() {
        return false;
    }
    if unsafe { max_scroll(pane, state.content_h_px) } <= 0 {
        state.wheel_rem = 0;
        return false;
    }
    let delta = ((wparam.0 >> 16) as u16) as i16 as i32;
    if delta == 0 {
        return true;
    }
    let line = scale_dpi(DEFAULT_LINE_STEP_LOGICAL, dpi).max(1);
    let (step, next_rem) = accumulate_wheel_step(state.wheel_rem, delta, line);
    state.wheel_rem = next_rem;
    if step != 0 {
        let target = state.scroll_pos.saturating_add(step);
        unsafe { scroll_to(pane, state, target) };
    }
    true
}

/// 按内容区逻辑坐标与当前 `scroll_pos` 局部失效视口内的矩形区域。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn invalidate_content_rect(
    pane: HWND,
    scroll_pos: i32,
    dpi: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pad_logical: i32,
) {
    if pane.is_invalid() {
        return;
    }
    let pad = scale_dpi(pad_logical, dpi);
    let rc = RECT {
        left: scale_dpi(x, dpi) - pad,
        top: scale_dpi(y, dpi) - scroll_pos - pad,
        right: scale_dpi(x + w, dpi) + pad,
        bottom: scale_dpi(y + h, dpi) - scroll_pos + pad,
    };
    unsafe {
        let _ = InvalidateRect(Some(pane), Some(&rc), false);
    }
}

unsafe extern "system" fn dispatch_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| unsafe {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if raw != 0 {
            let handler: PaneProc =
                std::mem::transmute::<*const c_void, PaneProc>(raw as *const c_void);
            if let Some(res) = handler(hwnd, msg, wparam, lparam) {
                return res;
            }
        }
        if msg == WM_VSCROLL {
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    })
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

#[cfg(test)]
mod tests {
    use super::accumulate_wheel_step;

    #[test]
    fn wheel_remainder_accumulates_and_resets_on_reverse() {
        assert_eq!(accumulate_wheel_step(0, -120, 28), (84, 0));
        assert_eq!(accumulate_wheel_step(0, 120, 28), (-84, 0));
        let (s1, r1) = accumulate_wheel_step(0, 1, 28);
        assert_eq!((s1, r1), (0, -84));
        let (s2, r2) = accumulate_wheel_step(r1, 1, 28);
        assert_eq!((s2, r2), (-1, -48));
        assert_eq!(accumulate_wheel_step(r2, -1, 28), (0, 84));
        assert_eq!(accumulate_wheel_step(r2, 0, 28), (0, r2));
    }
}
