//! 分段控件（`VooCatSegmented`）窗口过程、鼠标/键盘交互与点击提交判定。

use std::mem::size_of;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETCURSEL, CB_SETCURSEL, DLGC_WANTARROWS, DefWindowProcW, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, SetWindowLongPtrW, WM_CAPTURECHANGED, WM_ENABLE, WM_ERASEBKGND,
    WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCDESTROY, WM_PAINT, WM_SETFOCUS,
};

use super::paint::{hit_index, notify_change, paint};
use super::{SegState, WM_MOUSELEAVE_MSG, dpi_scale};

/// 松开鼠标时根据按下记录与命中索引决定是否切换选中项。
fn finish_click(pressed: Option<usize>, hit: Option<usize>, selected: usize) -> Option<usize> {
    let idx = pressed?;
    (Some(idx) == hit && idx != selected).then_some(idx)
}

pub(super) unsafe extern "system" fn seg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: 同一 UI 线程且参数由 Win32 消息派发传入。
        unsafe { seg_proc_inner(hwnd, msg, wparam, lparam) }
    }))
    .unwrap_or_else(|_| {
        // SAFETY: 捕获 panic 后交还默认窗口过程，避免跨 FFI 展开。
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    })
}

unsafe fn seg_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        drop(unsafe { Box::from_raw(raw as *mut SegState) });
        return LRESULT(0);
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETDLGCODE => LRESULT(DLGC_WANTARROWS as isize),
        CB_GETCURSEL => {
            let sel = unsafe { (*(raw as *const SegState)).selected };
            LRESULT(sel as isize)
        }
        CB_SETCURSEL => {
            unsafe {
                let st = &mut *(raw as *mut SegState);
                let count = st.labels.len().max(1);
                st.selected = wparam.0.min(count - 1);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(unsafe { (*(raw as *const SegState)).selected } as isize)
        }
        WM_PAINT => {
            unsafe { paint(hwnd, &*(raw as *const SegState)) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let (need_track, changed) = unsafe {
                let st = &mut *(raw as *mut SegState);
                let was_none = st.hovered.is_none();
                let next = hit_index(x, rc.right, dpi_scale(st.dpi), st.labels.len());
                let ch = next != st.hovered;
                st.hovered = next;
                (was_none && next.is_some(), ch)
            };
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            unsafe {
                let st = &mut *(raw as *mut SegState);
                if st.hovered.take().is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            // SAFETY: 同一 UI 线程；`SetFocus`/`SetCapture` 可能触发重入销毁，之后重新读取 `GWLP_USERDATA`。
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let _ = SetFocus(Some(hwnd));
                let _ = SetCapture(hwnd);
                let cur = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if cur == 0 {
                    return LRESULT(0);
                }
                let st = &mut *(cur as *mut SegState);
                st.pressed = hit_index(x, rc.right, dpi_scale(st.dpi), st.labels.len());
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            // SAFETY: 先在 `ReleaseCapture` 同步发送 `WM_CAPTURECHANGED` 前取出 `pressed`，释放捕获后再重读 `GWLP_USERDATA`。
            let changed = unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let pressed = (*(raw as *mut SegState)).pressed.take();
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                let cur = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if cur == 0 {
                    return LRESULT(0);
                }
                let st = &mut *(cur as *mut SegState);
                let hit = hit_index(x, rc.right, dpi_scale(st.dpi), st.labels.len());
                let next = finish_click(pressed, hit, st.selected);
                if let Some(idx) = next {
                    st.selected = idx;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                next.is_some()
            };
            if changed {
                // SAFETY: 不再持有 `SegState` 引用，可安全向父窗口发送 `CBN_SELCHANGE`。
                unsafe { notify_change(hwnd) };
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let changed = unsafe {
                let st = &mut *(raw as *mut SegState);
                let count = st.labels.len().max(1);
                let vk = wparam.0 as u16;
                let next = if vk == VK_LEFT.0 || vk == VK_UP.0 {
                    st.selected.saturating_sub(1)
                } else if vk == VK_RIGHT.0 || vk == VK_DOWN.0 {
                    (st.selected + 1).min(count - 1)
                } else if vk == VK_HOME.0 {
                    0
                } else if vk == VK_END.0 {
                    count - 1
                } else {
                    st.selected
                };
                if next != st.selected {
                    st.selected = next;
                    true
                } else {
                    false
                }
            };
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    notify_change(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_CAPTURECHANGED => {
            unsafe {
                let st = &mut *(raw as *mut SegState);
                if msg == WM_SETFOCUS {
                    st.focused = true;
                } else if msg == WM_KILLFOCUS {
                    st.focused = false;
                    st.pressed = None;
                } else if msg == WM_CAPTURECHANGED {
                    st.pressed = None;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::finish_click;

    #[test]
    fn finish_click_commits_only_on_matching_new_segment() {
        assert_eq!(finish_click(Some(1), Some(1), 0), Some(1));
        assert_eq!(finish_click(Some(1), Some(1), 1), None);
        assert_eq!(finish_click(Some(1), Some(0), 0), None);
        assert_eq!(finish_click(None, Some(1), 0), None);
        assert_eq!(finish_click(Some(1), None, 0), None);
    }
}
