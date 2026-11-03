//! 首次开箱输入浮窗的面板绘制、焦点环、DPI 切换与命令消息处理。

use whisker_render::ui::controls::render_macos_sheet_bg;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, FillRect, HDC, InvalidateRect, PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetFocus};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW, HTCAPTION, HideCaret,
    SendMessageW, SetWindowLongPtrW, WM_CHAR, WM_EXITSIZEMOVE, WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_MOVE, WM_NCLBUTTONDOWN, WM_SETFOCUS, WNDPROC,
};

use crate::ui::{
    DM_GETDEFID, blit_frame, ctlcolor_edit, ctlcolor_static, def_id_result, dpi_scale,
    invalidate_logical, segmented, theme, widgets,
};

use super::call_layout::{CALL_BADGE, KEY_INPUT, MODEL_INPUT, Rect2, URL_INPUT};
use super::controls::{FontHandles, apply_layout, show_custom_fields, snapshot_handles};
use super::*;

fn get_text(hwnd: HWND) -> String {
    // SAFETY: 读取同进程控件文本。
    unsafe { crate::window_text(hwnd) }
}

static NAME_EDIT_ORIG_PROC: AtomicIsize = AtomicIsize::new(0);
const GCS_COMPSTR: u32 = 0x0008;
const GCS_RESULTSTR: u32 = 0x0800;

fn push_action(action: OnboardUiAction) {
    let _ = ACTIONS.try_with(|q| q.try_borrow_mut().map(|mut g| g.push(action)));
}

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

fn open_console_url(sel: usize) {
    let url = match sel {
        0 => "https://open.bigmodel.cn/usercenter/apikeys",
        1 => "https://platform.deepseek.com/api_keys",
        _ => return,
    };
    let op = to_wide("open");
    let target = to_wide(url);
    // SAFETY: 用系统默认浏览器打开公开的 HTTPS 控制台网址。
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn input_rect_for_id(id: i32) -> Option<Rect2> {
    match id {
        ID_KEY_EDIT => Some(KEY_INPUT),
        ID_URL_EDIT => Some(URL_INPUT),
        ID_MODEL_EDIT => Some(MODEL_INPUT),
        _ => None,
    }
}

unsafe fn paint_window(hwnd: HWND) {
    let _ = with_window(|w| match w.kind {
        ActiveKind::Nameplate => {
            // 第三幕整窗填充透明色键，让下层 pet-art 鱼形铭牌与敲击火花无遮挡透出。
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
                unsafe {
                    let _ = FillRect(hdc, &rc, w.key_brush.0);
                }
            }
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
        }
        ActiveKind::Call => {
            let mut inputs = vec![KEY_INPUT.to_input(w.focused_id == ID_KEY_EDIT)];
            if w.custom {
                inputs.push(URL_INPUT.to_input(w.focused_id == ID_URL_EDIT));
                inputs.push(MODEL_INPUT.to_input(w.focused_id == ID_MODEL_EDIT));
            }
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
                let (pw, ph) = (
                    rc.right.saturating_sub(rc.left).max(0) as u32,
                    rc.bottom.saturating_sub(rc.top).max(0) as u32,
                );
                if let Some(f) = render_macos_sheet_bg(
                    pw,
                    ph,
                    dpi_scale(w.dpi),
                    theme::current(),
                    &inputs,
                    CALL_BADGE,
                    w.backdrop.as_ref(),
                ) {
                    unsafe { blit_frame(hdc, 0, 0, &f) };
                }
            }
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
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
            // 第四幕 Sheet 空白与标题区域支持直接拖动微调位置。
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
        title: next_title.0,
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        caption: next_fonts.caption,
    };
    let Some((handles, old_fonts, old_title)) = with_window_mut(|w| {
        w.dpi = new_dpi;
        w.backdrop = None;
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
        }
        theme::apply_tree_control_themes(hwnd);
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
            let dpi = with_window(|w| w.dpi).unwrap_or(96);
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            if unsafe { widgets::draw_owner_item(dis, dpi) } {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            let t = theme::current();
            let style = with_window(|w| {
                let fg = if ctrl == w.hint_label || ctrl == w.subtitle_label {
                    t.text_secondary
                } else {
                    t.text_primary
                };
                (fg, t.window_bg, w.brushes.window_bg)
            });
            style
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
                    unsafe { ctlcolor_edit(hdc, ctrl, &w.brushes) }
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
        WM_MOVE | WM_EXITSIZEMOVE => {
            if with_window_mut(|w| w.backdrop.take().is_some()).unwrap_or(false) {
                // SAFETY: 窗口移动或调整尺寸后旧模糊背板已失效，标记异步重绘。
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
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

fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let changed = with_window_mut(|w| {
        let prev = w.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        w.focused_id = next;
        (prev != next).then_some((w.dpi, prev, next))
    })
    .flatten();
    if let Some((dpi, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(r) = input_rect_for_id(target) {
                unsafe { invalidate_logical(hwnd, dpi, r.x - 5, r.y - 5, r.w + 10, r.h + 10) };
            }
        }
    }
}

fn handle_command(hwnd: HWND, id: i32, code: u32) {
    if matches!(id, ID_KEY_EDIT | ID_URL_EDIT | ID_MODEL_EDIT) {
        if code == EN_SETFOCUS {
            update_focus_ring(hwnd, id, true);
        } else if code == EN_KILLFOCUS {
            update_focus_ring(hwnd, id, false);
        }
    }
    let kind = with_window(|w| w.kind);
    match id {
        ID_NAME_EDIT => {
            if code == EN_SETFOCUS {
                push_action(OnboardUiAction::NameFocus);
            } else if code == EN_CHANGE
                && let Some(edit) = with_window(|w| w.name_edit)
            {
                push_action(OnboardUiAction::NameChanged(get_text(edit)));
            }
        }
        x if x == IDOK.0 && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => {
                if let Some(edit) = with_window(|w| w.name_edit) {
                    push_action(OnboardUiAction::NameConfirm(get_text(edit)));
                }
            }
            Some(ActiveKind::Call) => {
                let handles = with_window(|w| (w.planet_seg, w.key_edit, w.url_edit, w.model_edit));
                if let Some((seg, key_edit, url_edit, model_edit)) = handles {
                    let planet = match unsafe { segmented::get_sel(seg) } {
                        1 => "deepseek",
                        2 => "custom",
                        _ => "glm",
                    };
                    push_action(OnboardUiAction::CallSubmit {
                        planet: planet.to_string(),
                        key: get_text(key_edit),
                        base_url: get_text(url_edit),
                        model: get_text(model_edit),
                    });
                }
            }
            None => {}
        },
        x if x == IDCANCEL.0 && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
            Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
            None => {}
        },
        ID_PLANET_SEG if code == CBN_SELCHANGE => handle_planet_change(hwnd),
        ID_CONSOLE_BTN if code == BN_CLICKED => {
            if let Some(seg) = with_window(|w| w.planet_seg) {
                open_console_url(unsafe { segmented::get_sel(seg) });
            }
        }
        ID_CALL_KEEP if code == BN_CLICKED => push_action(OnboardUiAction::CallKeep),
        _ => {}
    }
}

fn handle_planet_change(hwnd: HWND) {
    let Some(seg) = with_window(|w| w.planet_seg) else {
        return;
    };
    let custom = unsafe { segmented::get_sel(seg) } == 2;
    let updated = with_window_mut(|w| {
        if w.custom == custom {
            None
        } else {
            w.custom = custom;
            w.backdrop = None;
            Some((w.dpi, snapshot_handles(w)))
        }
    })
    .flatten();
    if let Some((dpi, handles)) = updated {
        unsafe {
            show_custom_fields(
                handles.console_btn,
                [
                    handles.url_label,
                    handles.url_edit,
                    handles.model_label,
                    handles.model_edit,
                ],
                custom,
            );
            apply_layout(&handles, dpi, None);
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let (cw, ch) = client_size(ActiveKind::Call, custom);
            let (ow, oh) =
                outer_size_for_client(cw, ch, WIN_STYLE, win_ex_style(ActiveKind::Call), dpi);
            let work = work_area_for_point(wr.left, wr.bottom);
            let (nx, ny) = clamp_to_work(wr.left, wr.bottom.saturating_sub(oh), ow, oh, work);
            let _ = SetWindowPos(hwnd, None, nx, ny, ow, oh, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}
