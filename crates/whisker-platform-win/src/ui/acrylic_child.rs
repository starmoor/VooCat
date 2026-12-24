//! Win11 DWM Acrylic 浮窗内原生 GDI `EDIT`/`STATIC` 子控件不透明 Alpha 包装。
//!
//! 当父窗口调用 `DwmExtendFrameIntoClientArea(-1)` 启用整窗 Acrylic 玻璃时，原生 GDI `EDIT`/`STATIC`
//! 绘制文字与背景会把目标像素 Alpha 清零为 `0`，在浅色毛玻璃下透出纯白导致文字白块或消失。
//! 本模块通过轻量子类化拦截 `WM_PAINT`，借 `WM_PRINTCLIENT` 绘入 32 位 DIB 并将所有像素 Alpha 置为
//! `255` 后 `BitBlt` 回窗口 DC；全程仅使用现有 `gdi32`/`user32` API，不引入任何新 DLL 导出。

use std::{cell::RefCell, collections::HashMap};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, EndPaint, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW,
    SetWindowLongPtrW, WM_CHAR, WM_CLEAR, WM_CUT, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_PASTE,
    WM_PRINTCLIENT, WM_SETFOCUS, WM_SETTEXT, WM_TIMER, WM_UNDO, WNDPROC,
};

use crate::top_down_bgra_info;

const PRF_CLIENT_FLAG: isize = 0x0004;
const PRF_ERASEBKGND_FLAG: isize = 0x0008;
const EM_SETSEL_MSG: u32 = 0x00B1;
const WM_IME_ENDCOMPOSITION_MSG: u32 = 0x010E;
const WM_IME_COMPOSITION_MSG: u32 = 0x010F;
const MK_LBUTTON_MASK: usize = 0x0001;

thread_local! {
    /// 记录已挂载不透明包装的子控件原 `WNDPROC`，避免占用控件自身的 `GWLP_USERDATA`。
    static ORIG_PROCS: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
}

/// 将 32 位 BGRA/RGBA 像素缓冲中每个像素的 Alpha 通道强制置为 `255`（不透明）。
pub(crate) fn force_opaque_alpha(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px[3] = 255;
    }
}

/// 为 Acrylic 浮窗内的原生 `EDIT`/`STATIC` 子控件挂载不透明 Alpha 绘制子类（幂等）。
pub(crate) unsafe fn attach_acrylic_opaque(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    let key = hwnd.0 as isize;
    let already = ORIG_PROCS.with(|m| m.borrow().contains_key(&key));
    if already {
        return;
    }
    let target = acrylic_child_proc as *const () as isize;
    // SAFETY: 仅在 UI 线程对有效子控件安装一次子类过程，原过程保存在线程本地映射中。
    let prev = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target) };
    if prev != 0 && prev != target {
        ORIG_PROCS.with(|m| {
            m.borrow_mut().insert(key, prev);
        });
    }
}

fn lookup_orig_proc(hwnd: HWND) -> isize {
    ORIG_PROCS.with(|m| m.borrow().get(&(hwnd.0 as isize)).copied().unwrap_or(0))
}

unsafe fn call_orig(orig: isize, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if orig == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `orig` 来自 `SetWindowLongPtrW(GWLP_WNDPROC)` 返回的原窗口过程指针。
    let proc_fn: WNDPROC = unsafe { std::mem::transmute(orig) };
    unsafe { CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam) }
}

fn needs_recomposite_after(msg: u32, wparam: WPARAM) -> bool {
    matches!(
        msg,
        WM_CHAR
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_SETTEXT
            | WM_PASTE
            | WM_CUT
            | WM_CLEAR
            | WM_UNDO
            | EM_SETSEL_MSG
            | WM_IME_COMPOSITION_MSG
            | WM_IME_ENDCOMPOSITION_MSG
            | WM_TIMER
    ) || (msg == WM_MOUSEMOVE && (wparam.0 & MK_LBUTTON_MASK) != 0)
}

unsafe fn paint_opaque(hwnd: HWND, orig: isize) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if !hdc.is_invalid() {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            let w = rc.right.saturating_sub(rc.left);
            let h = rc.bottom.saturating_sub(rc.top);
            if w > 0 && h > 0 {
                let len = (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|n| n.checked_mul(4));
                let mem_dc = unsafe { CreateCompatibleDC(Some(hdc)) };
                if !mem_dc.is_invalid() {
                    let bmi = top_down_bgra_info(w, h);
                    let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
                    let hbmp = unsafe {
                        CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                            .unwrap_or_default()
                    };
                    if !hbmp.is_invalid()
                        && !bits.is_null()
                        && let Some(byte_len) = len
                    {
                        let old_bmp = unsafe { SelectObject(mem_dc, HGDIOBJ(hbmp.0)) };
                        let _ = unsafe {
                            call_orig(
                                orig,
                                hwnd,
                                WM_PRINTCLIENT,
                                WPARAM(mem_dc.0 as usize),
                                LPARAM(PRF_CLIENT_FLAG | PRF_ERASEBKGND_FLAG),
                            )
                        };
                        // SAFETY: `CreateDIBSection` 分配了 `w * h * 4` 字节的 32 位 BGRA 缓冲。
                        let dst =
                            unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), byte_len) };
                        force_opaque_alpha(dst);
                        let _ = unsafe { BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY) };
                        unsafe {
                            SelectObject(mem_dc, old_bmp);
                            let _ = DeleteObject(HGDIOBJ(hbmp.0));
                        }
                    } else if !hbmp.is_invalid() {
                        unsafe {
                            let _ = DeleteObject(HGDIOBJ(hbmp.0));
                        }
                    }
                    unsafe {
                        let _ = DeleteDC(mem_dc);
                    }
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn acrylic_child_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        acrylic_child_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or(LRESULT(0))
}

unsafe fn acrylic_child_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let orig = ORIG_PROCS
            .with(|m| m.borrow_mut().remove(&(hwnd.0 as isize)))
            .unwrap_or(0);
        if orig != 0 {
            let current = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
            if current == acrylic_child_proc as *const () as isize {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig);
                }
            }
        }
        return unsafe { call_orig(orig, hwnd, msg, wparam, lparam) };
    }
    let orig = lookup_orig_proc(hwnd);
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        unsafe { paint_opaque(hwnd, orig) };
        return LRESULT(0);
    }
    let res = unsafe { call_orig(orig, hwnd, msg, wparam, lparam) };
    if needs_recomposite_after(msg, wparam) {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::force_opaque_alpha;

    #[test]
    fn force_opaque_alpha_sets_every_pixel_alpha_to_255() {
        let mut buf = [10u8, 20, 30, 0, 200, 210, 220, 128, 0, 0, 0, 0];
        force_opaque_alpha(&mut buf);
        assert_eq!(buf, [10, 20, 30, 255, 200, 210, 220, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn force_opaque_alpha_ignores_trailing_incomplete_pixel() {
        let mut buf = [1u8, 2, 3, 0, 9, 8];
        force_opaque_alpha(&mut buf);
        assert_eq!(buf, [1, 2, 3, 255, 9, 8]);
    }
}
