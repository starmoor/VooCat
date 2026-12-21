//! 桌面内联快捷聊天栏的毛玻璃背板采集、窗口自绘与 DPI 切换重排。

use whisker_render::ui::{
    colorref,
    controls::{render_acrylic_call_bg, render_frosted_call_bg},
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
    EndPaint, HDC, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    ShowWindow,
};

use crate::ui::{
    CompositedLabel, UiFonts, blit_frame, dpi_scale, move_child, outer_size_for_client,
    paint_composited_frame, scale_dpi, set_child_font, theme,
};

use super::super::{
    CHAT_CORNER_RADIUS, CHAT_INPUT, CHAT_INPUT_RADIUS, CLIENT_H, CLIENT_W, HINT_RECT, Rect2,
    SEND_BTN, WIN_EX_STYLE, WIN_STYLE, apply_chat_round_region, with_window_mut,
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

/// 短暂隐身重截背后桌面区域，刷新 80% 真实高斯模糊背板；Win11 实时 Acrylic 下直接跳过。
pub(in crate::chat_input) unsafe fn refresh_chat_backdrop(hwnd: HWND) {
    let Some(dpi) = with_window_mut(|w| {
        if w.acrylic {
            return None;
        }
        w.capturing_backdrop = true;
        Some(w.dpi)
    })
    .flatten() else {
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

pub(super) unsafe fn paint_window(hwnd: HWND) {
    let _ = with_window_mut(|w| {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            let t = theme::current();
            let inputs = [CHAT_INPUT.to_input(w.focused)];
            if w.acrylic {
                if let Some(f) =
                    render_acrylic_call_bg(pw, ph, dpi_scale(w.dpi), t, &inputs, CHAT_INPUT_RADIUS)
                {
                    let hint_rc = RECT {
                        left: scale_dpi(HINT_RECT.0, w.dpi),
                        top: scale_dpi(HINT_RECT.1, w.dpi),
                        right: scale_dpi(HINT_RECT.0 + HINT_RECT.2, w.dpi),
                        bottom: scale_dpi(HINT_RECT.1 + HINT_RECT.3, w.dpi),
                    };
                    let label = CompositedLabel::left(
                        hint_rc,
                        w.fonts.caption,
                        t.text_secondary,
                        &w.last_hint,
                    );
                    let labels = if w.last_hint.is_empty() {
                        &[][..]
                    } else {
                        std::slice::from_ref(&label)
                    };
                    if !unsafe { paint_composited_frame(hwnd, hdc, &f, labels) } {
                        unsafe { blit_frame(hdc, 0, 0, &f) };
                    }
                    w.last_frame = Some(f);
                }
            } else {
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
        }
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    });
}

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    // SAFETY: `WM_DPICHANGED` 且调用方已校验 `lparam != 0`，指向系统建议矩形。
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let (body, semibold) = (next_fonts.body, next_fonts.semibold);
    let Some((edit, send_btn, old_fonts, acrylic)) = with_window_mut(|w| {
        w.dpi = new_dpi;
        w.backdrop = None;
        w.last_frame = None;
        let old = std::mem::replace(&mut w.fonts, next_fonts);
        (w.edit, w.send_btn, old, w.acrylic)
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
    // SAFETY: `WINDOW` 借用已释放，Win11 保持原生 Acrylic，非 Win11 重设圆角与模糊背板。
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
        if acrylic {
            let ok = theme::apply_window_acrylic(hwnd);
            let _ = with_window_mut(|w| w.acrylic = ok);
            theme::apply_tree_control_themes(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
        } else {
            theme::apply_window_chrome(hwnd);
            apply_chat_round_region(hwnd, ow, oh, new_dpi);
            theme::apply_tree_control_themes(hwnd);
            refresh_chat_backdrop(hwnd);
        }
    }
}
