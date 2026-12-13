//! 第三幕铭牌隐形输入框子类化（隐藏原生光标与上报 IME 组合击键）及画布文字绘制辅助。

use std::sync::atomic::{AtomicIsize, Ordering};

use whisker_render::ui::colorref;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW, HDC, HFONT,
    HGDIOBJ, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, GetWindowLongPtrW, HideCaret, SetWindowLongPtrW,
    WM_CHAR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_PAINT,
    WM_SETFOCUS, WNDPROC,
};

use super::super::OnboardUiAction;
use super::super::call_layout::Rect2;
use super::commands::push_action;
use crate::ui::scale_dpi;

static NAME_EDIT_ORIG_PROC: AtomicIsize = AtomicIsize::new(0);
const GCS_COMPSTR: u32 = 0x0008;
const GCS_RESULTSTR: u32 = 0x0800;

pub(in crate::onboard_input) unsafe fn subclass_name_edit(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    let target = name_edit_proc as *const () as isize;
    unsafe {
        if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == target {
            return;
        }
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target);
        if prev != 0 {
            NAME_EDIT_ORIG_PROC.store(prev, Ordering::Relaxed);
        }
    }
}

unsafe extern "system" fn name_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let prev = NAME_EDIT_ORIG_PROC.load(Ordering::Relaxed);
        let orig: WNDPROC = if prev != 0 {
            // SAFETY: prev 由 SetWindowLongPtrW(GWLP_WNDPROC) 返回的系统 EDIT 原始窗口过程地址。
            Some(unsafe {
                std::mem::transmute::<
                    isize,
                    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
                >(prev)
            })
        } else {
            None
        };
        let out = if orig.is_some() {
            unsafe { CallWindowProcW(orig, hwnd, msg, wparam, lparam) }
        } else {
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        };
        if matches!(
            msg,
            WM_SETFOCUS
                | WM_PAINT
                | WM_KEYDOWN
                | WM_CHAR
                | WM_IME_COMPOSITION
                | WM_IME_ENDCOMPOSITION
                | WM_LBUTTONDOWN
        ) {
            // 隐藏原生 EDIT 的 XOR 反转光标，避免在品红色键窗口上显露绿色竖线。
            unsafe {
                let _ = HideCaret(Some(hwnd));
            }
        }
        if msg == WM_IME_COMPOSITION {
            let flags = lparam.0 as u32;
            if (flags & GCS_COMPSTR) != 0 && (flags & GCS_RESULTSTR) == 0 {
                push_action(OnboardUiAction::NameComposeTick);
            }
        }
        out
    }));
    res.unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

pub(super) unsafe fn draw_canvas_text(
    hdc: HDC,
    dpi: i32,
    r: Rect2,
    font: HFONT,
    color: [u8; 4],
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left: scale_dpi(r.x, dpi),
        top: scale_dpi(r.y, dpi),
        right: scale_dpi(r.x + r.w, dpi),
        bottom: scale_dpi(r.y + r.h, dpi),
    };
    // SAFETY: `hdc` 处于当前 `BeginPaint`/`EndPaint` 期间，字体句柄在调用前还原。
    unsafe {
        let old = if !font.is_invalid() {
            SelectObject(hdc, HGDIOBJ(font.0))
        } else {
            HGDIOBJ::default()
        };
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(colorref(color)));
        let _ = DrawTextW(
            hdc,
            &mut wide,
            &mut rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        if !old.is_invalid() {
            SelectObject(hdc, old);
        }
    }
}
