//! 桌面内联快捷聊天栏的气泡风格自绘、焦点环、失焦自动收起与 DPI 切换。

use std::sync::atomic::Ordering;

use whisker_render::{frame::Frame, ui::colorref};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, HDC, InvalidateRect, PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, EN_KILLFOCUS, EN_SETFOCUS, GetClientRect, IDCANCEL, IDOK,
    PostMessageW, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND,
    WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_MOVE, WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE,
};

use crate::ui::{
    DM_GETDEFID, UiFonts, apply_window_chrome, blit_frame, ctlcolor_static, def_id_result,
    dpi_scale, invalidate_logical, move_child, outer_size_for_client, scale_dpi, set_child_font,
    theme, widgets,
};

use super::{
    CHAT_HWND, CHAT_INPUT, CLIENT_H, CLIENT_W, HINT_RECT, ID_CHAT_EDIT, SEND_BTN, SUBMISSIONS,
    WIN_EX_STYLE, WIN_STYLE, WINDOW, bubble_palette, destroy, with_window, with_window_mut,
};

/// 将源颜色按 alpha 混合到不透明目标像素上。
fn blend_px(dst: &mut [u8], src: [u8; 4], extra_alpha: f32) {
    let a = ((f32::from(src[3]) / 255.0) * extra_alpha).clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let inv = 1.0 - a;
    dst[0] = (f32::from(src[0]) * a + f32::from(dst[0]) * inv).round() as u8;
    dst[1] = (f32::from(src[1]) * a + f32::from(dst[1]) * inv).round() as u8;
    dst[2] = (f32::from(src[2]) * a + f32::from(dst[2]) * inv).round() as u8;
    dst[3] = 255;
}

/// 有符号圆角矩形距离函数（<= 0 在矩形内部）。
fn rounded_rect_sdf(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let qx = (px - cx).abs() - (w * 0.5 - r);
    let qy = (py - cy).abs() - (h * 0.5 - r);
    (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r
}

/// 渲染气泡风无边框面板背景：柔和模糊背板 + 暖色气泡填充 + 暖棕细描边 + 轻盈输入框描边。
fn render_bubble_surface(
    pw: u32,
    ph: u32,
    scale: f32,
    focused: bool,
    backdrop: Option<&Frame>,
) -> Option<Frame> {
    if pw == 0 || ph == 0 {
        return None;
    }
    let p = bubble_palette();
    let mut frame = Frame::empty(pw, ph);
    let has_bg = backdrop.is_some_and(|b| b.width == pw && b.height == ph);
    let (w, h) = (pw as f32, ph as f32);
    let border_w = (2.0 * scale).max(1.5);
    let radius = 10.0 * scale;
    let ix = CHAT_INPUT.0 as f32 * scale;
    let iy = CHAT_INPUT.1 as f32 * scale;
    let iw = CHAT_INPUT.2 as f32 * scale;
    let ih = CHAT_INPUT.3 as f32 * scale;
    let ir = 8.0 * scale;
    let in_stroke = if focused { 1.6 * scale } else { 1.0 * scale };
    let in_border_col = if focused {
        p.focus_border
    } else {
        p.input_border
    };

    for y in 0..ph {
        for x in 0..pw {
            let idx = ((y * pw + x) * 4) as usize;
            let dst = &mut frame.rgba[idx..idx + 4];
            if has_bg {
                let bg = &backdrop.unwrap().rgba[idx..idx + 4];
                dst.copy_from_slice(bg);
                dst[3] = 255;
            } else {
                dst.copy_from_slice(&[p.fill[0], p.fill[1], p.fill[2], 255]);
            }
            blend_px(dst, p.fill, 1.0);
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d_outer = rounded_rect_sdf(fx, fy, 1.0, 1.0, w - 2.0, h - 2.0, radius);
            if d_outer > -border_w && d_outer <= 1.0 {
                let cov = (1.0 - d_outer.max(0.0)).min((d_outer + border_w).clamp(0.0, 1.0));
                blend_px(dst, p.outline, cov);
            }
            let d_in = rounded_rect_sdf(fx, fy, ix, iy, iw, ih, ir);
            if d_in <= 0.5 {
                let cov = (0.5 - d_in).clamp(0.0, 1.0);
                blend_px(dst, p.input_fill, cov);
            }
            if d_in > -in_stroke && d_in <= 0.8 {
                let cov = (0.8 - d_in.max(0.0)).min((d_in + in_stroke).clamp(0.0, 1.0));
                blend_px(dst, in_border_col, cov);
            }
        }
    }
    Some(frame)
}

unsafe fn paint_window(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let (pw, ph) = (
            rc.right.saturating_sub(rc.left).max(0) as u32,
            rc.bottom.saturating_sub(rc.top).max(0) as u32,
        );
        let frame = with_window(|w| {
            render_bubble_surface(pw, ph, dpi_scale(w.dpi), w.focused, w.backdrop.as_ref())
        })
        .flatten();
        if let Some(f) = frame {
            unsafe { blit_frame(hdc, 0, 0, &f) };
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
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
            let p = bubble_palette();
            with_window(|w| unsafe { ctlcolor_static(hdc, p.hint, p.fill, w.brushes.fill) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let p = bubble_palette();
            with_window(|w| unsafe {
                SetTextColor(hdc, COLORREF(colorref(p.text)));
                SetBkColor(hdc, COLORREF(colorref(p.input_fill)));
                LRESULT(w.brushes.input.0 as isize)
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_ACTIVATE => {
            // 点击气泡外失焦时异步收起，避免在 WM_ACTIVATE 内部重入销毁或干扰中文 IME 选字。
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize {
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
