//! 桌面内联快捷聊天栏的 80% 磨砂毛玻璃自绘、焦点环、失焦自动收起与 DPI 切换。

use std::sync::atomic::Ordering;

use whisker_render::ui::{colorref, controls::render_frosted_call_bg};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
    EndPaint, HDC, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, EN_KILLFOCUS, EN_SETFOCUS, GetClientRect, HTCAPTION, IDCANCEL,
    IDOK, PostMessageW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW,
    SetWindowPos, ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_NCDESTROY,
    WM_NCLBUTTONDOWN, WM_PAINT, WM_SETTINGCHANGE,
};

use crate::ui::{
    DM_GETDEFID, UiFonts, apply_window_chrome, blit_frame, def_id_result, dpi_scale,
    invalidate_logical, move_child, outer_size_for_client, scale_dpi, set_child_font, theme,
    widgets,
};

use super::{
    CHAT_CORNER_RADIUS, CHAT_HWND, CHAT_INPUT, CHAT_INPUT_RADIUS, CLIENT_H, CLIENT_W,
    ChatInputBrush, HINT_RECT, ID_CHAT_EDIT, Rect2, SEND_BTN, SUBMISSIONS, WIN_EX_STYLE, WIN_STYLE,
    WINDOW, apply_chat_round_region, destroy, with_window, with_window_mut,
};

unsafe fn draw_canvas_text(hdc: HDC, dpi: i32, r: Rect2, font: HFONT, color: [u8; 4], text: &str) {
    if text.is_empty() {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left: scale_dpi(r.0, dpi),
        top: scale_dpi(r.1, dpi),
        right: scale_dpi(r.0 + r.2, dpi),
        bottom: scale_dpi(r.1 + r.3, dpi),
    };
    // SAFETY: `hdc` 处于 `BeginPaint`/`EndPaint` 期间，字体句柄在绘制后立即还原。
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

/// 短暂隐身重截背后桌面区域，刷新 80% 真实高斯模糊背板；期间屏蔽 `WM_ACTIVATE(WA_INACTIVE)` 防误关闭。
pub(super) unsafe fn refresh_chat_backdrop(hwnd: HWND) {
    let Some(dpi) = with_window_mut(|w| {
        w.capturing_backdrop = true;
        w.dpi
    }) else {
        return;
    };
    // SAFETY: 隐藏→截屏→免抢焦点恢复显示，均在当前 UI 线程执行。
    let fresh = unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let cap = theme::capture_blurred_backdrop(hwnd, dpi);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        cap
    };
    let _ = with_window_mut(|w| {
        w.backdrop = fresh;
        w.last_frame = None;
        w.capturing_backdrop = false;
    });
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe fn paint_window(hwnd: HWND) {
    let _ = with_window_mut(|w| {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            let t = theme::current();
            let inputs = [CHAT_INPUT.to_input(w.focused)];
            if let Some(f) = render_frosted_call_bg(
                pw,
                ph,
                dpi_scale(w.dpi),
                t,
                &inputs,
                CHAT_CORNER_RADIUS as f32,
                CHAT_INPUT_RADIUS,
                w.backdrop.as_ref(),
            ) {
                unsafe { blit_frame(hdc, 0, 0, &f) };
                w.last_frame = Some(f);
            }
            if !w.last_hint.is_empty() {
                unsafe {
                    draw_canvas_text(
                        hdc,
                        w.dpi,
                        HINT_RECT,
                        w.fonts.caption,
                        t.text_secondary,
                        &w.last_hint,
                    );
                }
            }
        }
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    });
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    // SAFETY: `WM_DPICHANGED` 且调用方已校验 `lparam != 0`，指向系统建议矩形。
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let (body, semibold) = (next_fonts.body, next_fonts.semibold);
    let Some((edit, send_btn, old_fonts)) = with_window_mut(|w| {
        w.dpi = new_dpi;
        w.backdrop = None;
        w.last_frame = None;
        let old = std::mem::replace(&mut w.fonts, next_fonts);
        (w.edit, w.send_btn, old)
    }) else {
        return;
    };
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    // SAFETY: 新字体已存入 `ChatWindow`，待全部子控件切换完成后再释放 `old_fonts`。
    unsafe {
        for (h, r, f) in [
            (edit, CHAT_INPUT.edit_inner(), body),
            (send_btn, SEND_BTN, semibold),
        ] {
            set_child_font(h, f);
            move_child(h, new_dpi, r.0, r.1, r.2, r.3);
        }
    }
    drop(old_fonts);
    // SAFETY: `WINDOW` 借用已释放，按建议矩形调整窗口、重设真圆角并刷新毛玻璃背板。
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
        apply_chat_round_region(hwnd, ow, oh, new_dpi);
        theme::apply_tree_control_themes(hwnd);
        refresh_chat_backdrop(hwnd);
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
            // SAFETY: `WM_DRAWITEM` 且 `lparam != 0`，指向系统提供的 `DRAWITEMSTRUCT`。
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let handled = with_window(|w| unsafe {
                widgets::draw_owner_item_with_backdrop(dis, w.dpi, hwnd, w.last_frame.as_ref())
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
            unsafe { refresh_chat_backdrop(hwnd) };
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
