//! 首次开箱输入浮窗的面板绘制、焦点环、DPI 切换与命令消息处理。
//! 子模块导航：命令分派与服务商切换 `commands`、铭牌输入框子类化与画布文字 `name_edit`。

use whisker_render::ui::{colorref, controls::render_frosted_call_bg};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, FillRect, HDC, InvalidateRect, PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, HTCAPTION, SW_SHOWNOACTIVATE, SendMessageW, WM_EXITSIZEMOVE, WM_NCLBUTTONDOWN,
};

use crate::ui::{
    DM_GETDEFID, blit_frame, ctlcolor_static, def_id_result, dpi_scale, segmented, theme, widgets,
};

use super::call_layout::{
    CALL_CORNER_RADIUS, CALL_INPUT_RADIUS, CALL_SPARK, CALL_TITLE, KEY_INPUT, Rect2, URL_INPUT,
    call_footer, model_row,
};
use super::controls::{FontHandles, apply_layout, snapshot_handles};
use super::note_layout::{NOTE_AGE_INPUT, NOTE_AGE_UNIT, NOTE_RANGE, NOTE_TITLE};
use super::*;

mod commands;
mod name_edit;
use commands::{handle_command, push_action};
use name_edit::draw_canvas_text;
pub(super) use name_edit::subclass_name_edit;

unsafe fn paint_window(hwnd: HWND) {
    let backdrop_sync = with_window_mut(|w| {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        let mut pending_sync = None;
        if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            match w.kind {
                ActiveKind::Package => {
                    let inputs = [NOTE_AGE_INPUT.to_input(w.focused_id == ID_NOTE_AGE_EDIT)];
                    let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
                    let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
                    let frame_changed = w
                        .last_call_frame
                        .as_ref()
                        .is_none_or(|prev| prev.width != pw || prev.height != ph);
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
                        if frame_changed {
                            pending_sync = Some((
                                HWND::default(),
                                None,
                                vec![w.note_breed_btn, w.note_shuffle_btn],
                            ));
                        }
                        w.last_call_frame = Some(f);
                    }
                    let (dpi, body_f, semi_f, cap_f) =
                        (w.dpi, w.fonts.body, w.fonts.semibold, w.fonts.caption);
                    unsafe {
                        draw_canvas_text(
                            hdc,
                            dpi,
                            NOTE_TITLE,
                            semi_f,
                            t.text_primary,
                            "猫星寄出便签",
                        );
                        draw_canvas_text(
                            hdc,
                            dpi,
                            NOTE_RANGE,
                            cap_f,
                            t.text_secondary,
                            "月龄 2–360 · 可编辑",
                        );
                        draw_canvas_text(hdc, dpi, NOTE_AGE_UNIT, body_f, t.text_secondary, "个月");
                    }
                }
                ActiveKind::Nameplate => unsafe {
                    // 第三幕整窗填充透明色键，让下层 pet-art 鱼形铭牌与敲击火花无遮挡透出。
                    let _ = FillRect(hdc, &rc, w.key_brush.0);
                },
                ActiveKind::Call => {
                    let mrow = model_row(w.custom);
                    let mut inputs = vec![KEY_INPUT.to_input(w.focused_id == ID_KEY_EDIT)];
                    if w.custom {
                        inputs.push(URL_INPUT.to_input(w.focused_id == ID_URL_EDIT));
                    }
                    inputs.push(mrow.input.to_input(w.focused_id == ID_MODEL_EDIT));
                    let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
                    let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
                    let frame_changed = w
                        .last_call_frame
                        .as_ref()
                        .is_none_or(|prev| prev.width != pw || prev.height != ph);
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
                        if frame_changed {
                            let mut seg_rc = RECT::default();
                            let seg_slice = if !w.planet_seg.is_invalid()
                                && unsafe { GetClientRect(w.planet_seg, &mut seg_rc).is_ok() }
                            {
                                let sw = seg_rc.right.saturating_sub(seg_rc.left).max(0) as u32;
                                let sh = seg_rc.bottom.saturating_sub(seg_rc.top).max(0) as u32;
                                unsafe { widgets::slice_backdrop(hwnd, w.planet_seg, &f, sw, sh) }
                            } else {
                                None
                            };
                            pending_sync = Some((
                                w.planet_seg,
                                seg_slice,
                                vec![
                                    w.console_btn,
                                    w.model_pick_btn,
                                    w.model_fetch_btn,
                                    w.keep_btn,
                                    w.skip_btn,
                                    w.call_btn,
                                ],
                            ));
                        }
                        w.last_call_frame = Some(f);
                    }
                    let (dpi, title_f, cap_f) = (w.dpi, w.title_font.0, w.fonts.caption);
                    let tx = (CALL_SPARK.x as i32).min(KEY_INPUT.x);
                    let tr = Rect2::new(tx, CALL_TITLE.y, KEY_INPUT.w, CALL_TITLE.h);
                    let display_hint = if !w.model_hint.is_empty() {
                        w.model_hint.as_str()
                    } else {
                        w.last_hint.as_str()
                    };
                    unsafe {
                        draw_canvas_text(hdc, dpi, tr, title_f, t.text_primary, "呼叫喵星");
                        if !display_hint.is_empty() {
                            let hr = call_footer(w.custom).hint;
                            draw_canvas_text(hdc, dpi, hr, cap_f, t.text_secondary, display_hint);
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        pending_sync
    })
    .flatten();
    if let Some((seg, slice, children)) = backdrop_sync {
        // SAFETY: `EndPaint` 已结束且 `RefCell` 借用已释放；仅当背板帧重建时刷新分段控件切片与磨砂子按钮。
        unsafe {
            if !seg.is_invalid() {
                segmented::set_backdrop(seg, slice);
            }
            for child in children {
                if !child.is_invalid() {
                    let _ = InvalidateRect(Some(child), None, false);
                }
            }
        }
    }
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
            ActiveKind::Package if hit_in(NOTE_AGE_INPUT) => (Some(w.note_age_edit), false),
            ActiveKind::Package => (None, true),
            ActiveKind::Nameplate => (Some(w.name_edit), false),
            ActiveKind::Call if hit_in(KEY_INPUT) => (Some(w.key_edit), false),
            ActiveKind::Call if w.custom && hit_in(URL_INPUT) => (Some(w.url_edit), false),
            ActiveKind::Call if hit_in(model_row(w.custom).input) => (Some(w.model_edit), false),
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
        if is_frosted(handles.kind) {
            theme::apply_window_chrome(hwnd);
            apply_call_round_region(hwnd, ow, oh, new_dpi);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// 磨砂浮窗拖动或尺寸变更结束后短暂隐身重截背后桌面，刷新 80% 真实高斯模糊背板。
pub(super) unsafe fn refresh_call_backdrop(hwnd: HWND) {
    let Some(dpi) = with_window(|w| is_frosted(w.kind).then_some(w.dpi)).flatten() else {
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
                let frame = is_frosted(w.kind)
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
                Some(ActiveKind::Package) | None => {}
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
