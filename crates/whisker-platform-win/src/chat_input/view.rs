//! 桌面内联快捷聊天栏的窗口过程、焦点环切换、失焦自动收起与命令分发。

use std::sync::atomic::Ordering;

use whisker_render::ui::colorref;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{HDC, SetBkColor, SetTextColor};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, EN_KILLFOCUS, EN_SETFOCUS, HTCAPTION, IDCANCEL, IDOK, PostMessageW,
    SendMessageW, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DPICHANGED,
    WM_DRAWITEM, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_NCDESTROY, WM_NCLBUTTONDOWN,
    WM_PAINT, WM_SETTINGCHANGE,
};

use crate::ui::{DM_GETDEFID, def_id_result, invalidate_logical, scale_dpi, theme, widgets};

use super::{
    CHAT_HWND, CHAT_INPUT, ChatInputBrush, ID_CHAT_EDIT, SUBMISSIONS, WINDOW, destroy, with_window,
    with_window_mut,
};

mod render;
pub(super) use render::refresh_chat_backdrop;

fn update_focus_ring(hwnd: HWND, gained: bool) {
    let changed = with_window_mut(|w| {
        let prev = w.focused;
        w.focused = gained;
        (prev != gained).then_some(w.dpi)
    })
    .flatten();
    if let Some(dpi) = changed {
        // SAFETY: `hwnd` 为当前 UI 线程快捷聊天栏，扩大 5px 覆盖聚焦柔蓝光晕。
        unsafe {
            invalidate_logical(
                hwnd,
                dpi,
                CHAT_INPUT.0 - 5,
                CHAT_INPUT.1 - 5,
                CHAT_INPUT.2 + 10,
                CHAT_INPUT.3 + 10,
            );
        }
    }
}

fn handle_command(hwnd: HWND, id: i32, code: u32) {
    if id == ID_CHAT_EDIT {
        if code == EN_SETFOCUS {
            update_focus_ring(hwnd, true);
        } else if code == EN_KILLFOCUS {
            update_focus_ring(hwnd, false);
        }
        return;
    }
    if id == IDOK.0 && code == BN_CLICKED {
        let target = with_window(|w| (!w.busy).then_some(w.edit)).flatten();
        if let Some(edit) = target {
            // SAFETY: 读取同进程输入框文本。
            let text = unsafe { crate::window_text(edit) };
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                super::state::record_history(trimmed);
                let _ = SUBMISSIONS
                    .try_with(|q| q.try_borrow_mut().map(|mut g| g.push(trimmed.to_string())));
            }
        }
    } else if id == IDCANCEL.0 && code == BN_CLICKED {
        destroy();
    }
}

pub(super) unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            // SAFETY: 同一 UI 线程响应 `WM_PAINT`。
            unsafe { render::paint_window(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(IDOK.0),
        WM_DRAWITEM if lparam.0 != 0 => {
            // SAFETY: `WM_DRAWITEM` 且 `lparam != 0`，指向系统提供的 `DRAWITEMSTRUCT`。
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let handled = with_window(|w| unsafe {
                if w.acrylic {
                    widgets::draw_owner_item_acrylic(dis, w.dpi, hwnd)
                } else {
                    widgets::draw_owner_item_with_backdrop(dis, w.dpi, hwnd, w.last_frame.as_ref())
                }
            })
            .unwrap_or(false);
            if handled {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let t = theme::current();
            with_window(|w| unsafe {
                // 输入框底色与 `render_frosted_call_bg` 圆角填充 100% 字节级一致，杜绝露边方块。
                SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
                SetBkColor(hdc, COLORREF(colorref(ChatInputBrush::current_rgba())));
                LRESULT(w.input_brush.0.0 as isize)
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_ACTIVATE => {
            // 点击浮窗外失焦时异步收起；短暂隐身截取背后毛玻璃背板期间忽略失焦通知。
            let inactive = (wparam.0 & 0xFFFF) == WA_INACTIVE as usize;
            let capturing = with_window(|w| w.capturing_backdrop).unwrap_or(false);
            if inactive && !capturing {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let edit = with_window(|w| {
                let hit = px >= scale_dpi(CHAT_INPUT.0, w.dpi)
                    && px < scale_dpi(CHAT_INPUT.0 + CHAT_INPUT.2, w.dpi)
                    && py >= scale_dpi(CHAT_INPUT.1, w.dpi)
                    && py < scale_dpi(CHAT_INPUT.1 + CHAT_INPUT.3, w.dpi);
                hit.then_some(w.edit)
            })
            .flatten();
            if let Some(edit) = edit {
                // SAFETY: 聚焦同线程子输入框。
                unsafe {
                    let _ = SetFocus(Some(edit));
                }
            } else {
                // 空白区支持直接拖动微调位置，释放后自动刷新背后毛玻璃。
                unsafe {
                    let _ = ReleaseCapture();
                    SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        Some(WPARAM(HTCAPTION as usize)),
                        Some(LPARAM(0)),
                    );
                }
            }
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            // SAFETY: 拖动结束后重新截取背后桌面刷新 80% 高斯模糊背板。
            unsafe { render::refresh_chat_backdrop(hwnd) };
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            // SAFETY: 已校验 `lparam != 0`。
            unsafe { render::handle_dpi_changed(hwnd, wparam, lparam) };
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            handle_command(hwnd, id, code);
            LRESULT(0)
        }
        WM_CLOSE => {
            destroy();
            LRESULT(0)
        }
        WM_NCDESTROY => {
            CHAT_HWND.store(0, Ordering::Relaxed);
            let _ = WINDOW
                .try_with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()))
                .ok()
                .flatten();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }));
    res.unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
