//! 桌面内联快捷聊天栏的面板绘制、焦点环、DPI 切换与窗口消息过程。

use std::sync::atomic::Ordering;

use whisker_render::ui::{CardSpec, PanelSurface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HDC, InvalidateRect};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, EN_KILLFOCUS, EN_SETFOCUS, IDCANCEL, IDOK, SWP_NOACTIVATE,
    SWP_NOZORDER, SetWindowPos, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_MOVE,
    WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE,
};

use crate::ui::{
    DM_GETDEFID, UiFonts, apply_window_chrome, ctlcolor_edit, ctlcolor_static, def_id_result,
    invalidate_logical, move_child, outer_size_for_client, paint_panel_bg_with_backdrop, scale_dpi,
    set_child_font, theme, widgets,
};

use super::{
    CHAT_HWND, CHAT_INPUT, CLIENT_H, CLIENT_W, HINT_RECT, ID_CHAT_EDIT, SEND_BTN, SUBMISSIONS,
    WIN_EX_STYLE, WIN_STYLE, WINDOW, destroy, with_window, with_window_mut,
};

unsafe fn paint_window(hwnd: HWND) {
    let _ = with_window(|w| {
        let cards = [CardSpec::new(12.0, 10.0, 340.0, 56.0)];
        let inputs = [CHAT_INPUT.to_input(w.focused)];
        let surface = PanelSurface {
            bg: theme::current().window_bg,
            cards: &cards,
            dividers: &[],
            inputs: &inputs,
        };
        // SAFETY: `hwnd` 为当前 UI 线程快捷聊天栏，绘制回调不重入 `WINDOW`。
        unsafe { paint_panel_bg_with_backdrop(hwnd, w.dpi, &surface, w.backdrop.as_ref()) };
    });
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    // SAFETY: `WM_DPICHANGED` 且调用方已校验 `lparam != 0`，指向系统建议矩形。
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let (body, semibold, caption) = (next_fonts.body, next_fonts.semibold, next_fonts.caption);
    let Some((edit, send_btn, hint_label, old_fonts)) = with_window_mut(|w| {
        w.dpi = new_dpi;
        w.backdrop = None;
        let old = std::mem::replace(&mut w.fonts, next_fonts);
        (w.edit, w.send_btn, w.hint_label, old)
    }) else {
        return;
    };
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    // SAFETY: 新字体已存入 `ChatWindow`，待全部子控件切换完成后再释放 `old_fonts`。
    unsafe {
        for (h, r, f) in [
            (edit, CHAT_INPUT.edit_inner(), body),
            (send_btn, SEND_BTN, semibold),
            (hint_label, HINT_RECT, caption),
        ] {
            set_child_font(h, f);
            move_child(h, new_dpi, r.0, r.1, r.2, r.3);
        }
    }
    drop(old_fonts);
    // SAFETY: `WINDOW` 借用已释放，按建议矩形调整窗口并刷新外观。
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn update_focus_ring(hwnd: HWND, gained: bool) {
    let changed = with_window_mut(|w| {
        let prev = w.focused;
        w.focused = gained;
        (prev != gained).then_some(w.dpi)
    })
    .flatten();
    if let Some(dpi) = changed {
        // SAFETY: `hwnd` 为当前 UI 线程快捷聊天栏。
        unsafe {
            invalidate_logical(
                hwnd,
                dpi,
                CHAT_INPUT.0 - 4,
                CHAT_INPUT.1 - 4,
                CHAT_INPUT.2 + 8,
                CHAT_INPUT.3 + 8,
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
            unsafe { paint_window(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(IDOK.0),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dpi = with_window(|w| w.dpi).unwrap_or(96);
            // SAFETY: `WM_DRAWITEM` 且 `lparam != 0`，指向系统提供的 `DRAWITEMSTRUCT`。
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            if unsafe { widgets::draw_owner_item(dis, dpi) } {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let t = theme::current();
            with_window(|w| unsafe {
                ctlcolor_static(hdc, t.text_secondary, t.window_bg, w.brushes.window_bg)
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_window(|w| unsafe { ctlcolor_edit(hdc, ctrl, &w.brushes) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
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
            }
            LRESULT(0)
        }
        WM_MOVE | WM_EXITSIZEMOVE => {
            if with_window_mut(|w| w.backdrop.take().is_some()).unwrap_or(false) {
                // SAFETY: 窗口移动或调整尺寸后旧模糊背板已失效，标记异步重绘。
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            // SAFETY: 已校验 `lparam != 0`。
            unsafe { handle_dpi_changed(hwnd, wparam, lparam) };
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
