//! 首次开箱输入浮窗的面板绘制、焦点环、DPI 切换与命令消息处理。
//! 子模块导航：命令分派与服务商切换 `commands`。

use whisker_render::ui::{colorref, controls::render_frosted_call_bg};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
    EndPaint, FillRect, HDC, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW, HTCAPTION, HideCaret,
    SW_SHOWNOACTIVATE, SendMessageW, SetWindowLongPtrW, WM_CHAR, WM_EXITSIZEMOVE,
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_NCLBUTTONDOWN, WM_SETFOCUS, WNDPROC,
};

use crate::ui::{
    DM_GETDEFID, blit_frame, ctlcolor_static, def_id_result, dpi_scale, theme, widgets,
};

use super::call_layout::{
    CALL_CORNER_RADIUS, CALL_INPUT_RADIUS, CALL_SPARK, CALL_TITLE, KEY_INPUT, MODEL_INPUT, Rect2,
    URL_INPUT, call_footer,
};
use super::controls::{FontHandles, apply_layout, snapshot_handles};
use super::*;

mod commands;
use commands::{handle_command, push_action};

static NAME_EDIT_ORIG_PROC: AtomicIsize = AtomicIsize::new(0);
const GCS_COMPSTR: u32 = 0x0008;
const GCS_RESULTSTR: u32 = 0x0800;

pub(super) unsafe fn subclass_name_edit(hwnd: HWND) {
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

unsafe fn draw_canvas_text(hdc: HDC, dpi: i32, r: Rect2, font: HFONT, color: [u8; 4], text: &str) {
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

unsafe fn paint_window(hwnd: HWND) {
    let _ = with_window_mut(|w| {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            match w.kind {
                ActiveKind::Nameplate => unsafe {
                    // 第三幕整窗填充透明色键，让下层 pet-art 鱼形铭牌与敲击火花无遮挡透出。
                    let _ = FillRect(hdc, &rc, w.key_brush.0);
                },
                ActiveKind::Call => {
                    let mut inputs = vec![KEY_INPUT.to_input(w.focused_id == ID_KEY_EDIT)];
                    if w.custom {
                        inputs.push(URL_INPUT.to_input(w.focused_id == ID_URL_EDIT));
                        inputs.push(MODEL_INPUT.to_input(w.focused_id == ID_MODEL_EDIT));
                    }
                    let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
                    let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
                    let t = theme::current();
                    if let Some(f) = render_frosted_call_bg(
                        pw,
                        ph,
                        dpi_scale(w.dpi),
                        t,
                        &inputs,
                        CALL_CORNER_RADIUS as f32,
                        CALL_INPUT_RADIUS,
                        w.backdrop.as_ref(),
                    ) {
                        unsafe { blit_frame(hdc, 0, 0, &f) };
                        w.last_call_frame = Some(f);
                    }
                    let (dpi, title_f, cap_f) = (w.dpi, w.title_font.0, w.fonts.caption);
                    let tx = (CALL_SPARK.x as i32).min(KEY_INPUT.x);
                    let tr = Rect2::new(tx, CALL_TITLE.y, KEY_INPUT.w, CALL_TITLE.h);
                    unsafe {
                        draw_canvas_text(hdc, dpi, tr, title_f, t.text_primary, "呼叫喵星");
                        if !w.last_hint.is_empty() {
                            let hr = call_footer(w.custom).hint;
                            draw_canvas_text(hdc, dpi, hr, cap_f, t.text_secondary, &w.last_hint);
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    });
}

unsafe fn handle_focus_click(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let action = with_window(|w| {
        let hit_in = |r: Rect2| {
            px >= scale_dpi(r.x, w.dpi)
                && px < scale_dpi(r.x + r.w, w.dpi)
                && py >= scale_dpi(r.y, w.dpi)
                && py < scale_dpi(r.y + r.h, w.dpi)
        };
        match w.kind {
            ActiveKind::Nameplate => (Some(w.name_edit), false),
            ActiveKind::Call if hit_in(KEY_INPUT) => (Some(w.key_edit), false),
            ActiveKind::Call if w.custom && hit_in(URL_INPUT) => (Some(w.url_edit), false),
            ActiveKind::Call if w.custom && hit_in(MODEL_INPUT) => (Some(w.model_edit), false),
            ActiveKind::Call => (None, true),
        }
    });
    match action {
        Some((Some(_), _)) if with_window(|w| w.kind == ActiveKind::Nameplate).unwrap_or(false) => {
            focus_nameplate();
        }
        Some((Some(edit), _)) => unsafe {
            let _ = SetFocus(Some(edit));
        },
        Some((None, true)) => {
            // 第四幕 80% 磨砂浮窗空白与标题区域支持直接拖动微调位置。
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
        _ => {}
    }
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    // SAFETY: `WM_DPICHANGED` 且已校验 `lparam != 0`，指向系统建议矩形。
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let next_title = TitleFont::new(new_dpi);
    let font_handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
    };
    let Some((handles, old_fonts, old_title)) = with_window_mut(|w| {
        w.dpi = new_dpi;
        w.backdrop = None;
        w.last_call_frame = None;
        let old_f = std::mem::replace(&mut w.fonts, next_fonts);
        let old_t = std::mem::replace(&mut w.title_font, next_title);
        (snapshot_handles(w), old_f, old_t)
    }) else {
        return;
    };
    let (cw, ch) = client_size(handles.kind, handles.custom);
    let (ow, oh) = outer_size_for_client(cw, ch, WIN_STYLE, win_ex_style(handles.kind), new_dpi);
    // SAFETY: 新字体已存入 `OnboardWindow`，待全部子控件切换完成后再释放旧字体。
    unsafe { apply_layout(&handles, new_dpi, Some(font_handles)) };
    drop(old_fonts);
    drop(old_title);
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
        if handles.kind == ActiveKind::Call {
            theme::apply_window_chrome(hwnd);
            apply_call_round_region(hwnd, ow, oh, new_dpi);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// 第四幕拖动或尺寸变更结束后短暂隐身重截背后桌面，刷新 80% 真实高斯模糊背板。
pub(super) unsafe fn refresh_call_backdrop(hwnd: HWND) {
    let Some(dpi) = with_window(|w| (w.kind == ActiveKind::Call).then_some(w.dpi)).flatten() else {
        return;
    };
    // SAFETY: 短暂隐藏当前无边框浮窗截取背后桌面后立即免抢焦点恢复显示。
    let fresh = unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let cap = theme::capture_blurred_backdrop(hwnd, dpi);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        cap
    };
    let _ = with_window_mut(|w| {
        w.backdrop = fresh;
        w.last_call_frame = None;
    });
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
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
            unsafe { paint_window(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(IDOK.0),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let handled = with_window(|w| {
                let frame = (w.kind == ActiveKind::Call)
                    .then_some(w.last_call_frame.as_ref())
                    .flatten();
                unsafe { widgets::draw_owner_item_with_backdrop(dis, w.dpi, hwnd, frame) }
            })
            .unwrap_or(false);
            if handled {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let t = theme::current();
            with_window(|w| (t.text_primary, t.window_bg, w.brushes.window_bg))
                .map(|(fg, bg, br)| unsafe { ctlcolor_static(hdc, fg, bg, br) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_window(|w| {
                if w.kind == ActiveKind::Nameplate && ctrl == w.name_edit {
                    // 第三幕隐形 EDIT 使用透明色键背景与同色文字，仅保留焦点与 IME 候选框定位。
                    unsafe {
                        SetTextColor(hdc, COLORREF(NAMEPLATE_COLOR_KEY));
                        SetBkColor(hdc, COLORREF(NAMEPLATE_COLOR_KEY));
                    }
                    LRESULT(w.key_brush.0.0 as isize)
                } else {
                    // 第四幕输入框底色与 `render_frosted_call_bg` 圆角内部填充 100% 字节级一致。
                    let t = theme::current();
                    unsafe {
                        SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
                        SetBkColor(hdc, COLORREF(colorref(CallInputBrush::current_rgba())));
                    }
                    LRESULT(w.call_input_brush.0.0 as isize)
                }
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_LBUTTONDOWN => {
            unsafe { handle_focus_click(hwnd, lparam) };
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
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
        WM_EXITSIZEMOVE => {
            unsafe { refresh_call_backdrop(hwnd) };
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            match with_window(|w| w.kind) {
                Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
                Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
                None => {}
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            ONBOARD_HWND.store(0, Ordering::Relaxed);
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
