//! 调试窗口垂直滚动条位置更新与 `WM_VSCROLL` 消息处理。

use std::mem::size_of;

use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::WindowsAndMessaging::{
    GetScrollInfo, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP, SB_THUMBPOSITION,
    SB_THUMBTRACK, SB_TOP, SB_VERT, SCROLLBAR_COMMAND, SCROLLINFO, SIF_ALL, SIF_POS, SW_INVALIDATE,
    SW_SCROLLCHILDREN, ScrollWindowEx,
};

use crate::ui::scale_dpi;

use super::{CONTENT_H_LOGICAL, DEBUG_WIN, LINE_STEP_LOGICAL, client_size, set_wheel_rem};

pub(in crate::debug_window) unsafe fn set_scroll_pos(pane: HWND, target: i32) {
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

pub(super) unsafe fn handle_vscroll(pane: HWND, wparam: WPARAM) {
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
