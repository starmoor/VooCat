//! 模型候选下拉弹窗与内嵌列表框的 Win32 窗口过程及子类化回调。

use whisker_render::ui::colorref;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, HDC, HGDIOBJ, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW,
    LB_GETCURSEL, SendMessageW, SetWindowLongPtrW, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_CTLCOLORLISTBOX, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_NCDESTROY, WM_PAINT, WNDPROC,
};

use super::super::{ctlcolor_listbox, theme};
use super::{finish_picker, with_picker};

struct ListSub {
    prev_proc: WNDPROC,
    mouse_down: bool,
}

pub(super) unsafe fn subclass_list(list: HWND) {
    let ptr = Box::into_raw(Box::new(ListSub {
        prev_proc: None,
        mouse_down: false,
    }));
    unsafe {
        SetWindowLongPtrW(list, GWLP_USERDATA, ptr as isize);
        let prev = SetWindowLongPtrW(list, GWLP_WNDPROC, list_proc as *const () as isize);
        (*ptr).prev_proc = std::mem::transmute::<isize, WNDPROC>(prev);
    }
}

unsafe fn call_prev(prev: WNDPROC, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if prev.is_some() {
            CallWindowProcW(prev, hwnd, msg, wp, lp)
        } else {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

fn point_in_client(hwnd: HWND, lparam: LPARAM) -> bool {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc).is_ok()
            && x >= rc.left
            && x < rc.right
            && y >= rc.top
            && y < rc.bottom
    }
}

unsafe extern "system" fn list_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if raw == 0 {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(raw as *mut ListSub);
            return call_prev(boxed.prev_proc, hwnd, msg, wparam, lparam);
        }
        let prev = (*(raw as *const ListSub)).prev_proc;
        match msg {
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_RETURN.0 {
                    let sel = SendMessageW(hwnd, LB_GETCURSEL, None, None).0;
                    finish_picker((sel >= 0).then_some(sel as usize));
                    return LRESULT(0);
                }
                if vk == VK_ESCAPE.0 {
                    finish_picker(None);
                    return LRESULT(0);
                }
                call_prev(prev, hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                (*(raw as *mut ListSub)).mouse_down = true;
                call_prev(prev, hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                let was_down = std::mem::replace(&mut (*(raw as *mut ListSub)).mouse_down, false);
                let res = call_prev(prev, hwnd, msg, wparam, lparam);
                if was_down && point_in_client(hwnd, lparam) {
                    let sel = SendMessageW(hwnd, LB_GETCURSEL, None, None).0;
                    if sel >= 0 {
                        finish_picker(Some(sel as usize));
                    }
                }
                res
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                (*(raw as *mut ListSub)).mouse_down = false;
                call_prev(prev, hwnd, msg, wparam, lparam)
            }
            _ => call_prev(prev, hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

pub(super) unsafe extern "system" fn picker_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rc = RECT::default();
                if GetClientRect(hwnd, &mut rc).is_ok() {
                    let br =
                        CreateSolidBrush(COLORREF(colorref(theme::current().card_border_solid)));
                    if !br.is_invalid() {
                        let _ = FillRect(hdc, &rc, br);
                        let _ = DeleteObject(HGDIOBJ(br.0));
                    }
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            with_picker(|st| unsafe { ctlcolor_listbox(hdc, &st.brushes) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            if with_picker(|st| st.armed).unwrap_or(false) {
                finish_picker(None);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = with_picker(|st| st.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
