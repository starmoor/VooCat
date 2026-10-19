//! 设置面板的消息分发、自绘背景、焦点环、DPI 切换与提醒/实例操作辅助函数。

use whisker_render::ui::PanelSurface;
use windows::Win32::Graphics::Gdi::{HDC, InvalidateRect};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;

use crate::ui::{
    DM_GETDEFID, ctlcolor_edit, ctlcolor_listbox, ctlcolor_static, def_id_result,
    invalidate_logical, paint_panel_bg, scale_dpi, theme, widgets,
};

use super::controls::{CARDS, DIVIDERS, INPUT_FRAMES, apply_layout};
use super::*;

pub(super) unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { dialog_proc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn paint_dialog(hwnd: HWND) {
    let Some((dpi, focused_id)) = with_active(|s| (s.dpi, s.focused_id)) else {
        return;
    };
    let inputs = INPUT_FRAMES.map(|(id, r)| r.to_input(focused_id == id));
    let surface = PanelSurface {
        bg: theme::current().window_bg,
        cards: &CARDS,
        dividers: &DIVIDERS,
        inputs: &inputs,
    };
    unsafe { paint_panel_bg(hwnd, dpi, &surface) };
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    unsafe { apply_layout(hwnd, new_dpi, &next_fonts) };
    let old_fonts = with_active(|s| {
        s.dpi = new_dpi;
        std::mem::replace(&mut s.fonts, next_fonts)
    });
    drop(old_fonts);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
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
        theme::apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let changed = with_active(|s| {
        let prev = s.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        s.focused_id = next;
        (prev != next).then_some((s.dpi, prev, next))
    })
    .flatten();
    if let Some((dpi, prev, next)) = changed {
        for target in [prev, next] {
            if let Some((_, r)) = INPUT_FRAMES.iter().find(|&&(fid, _)| fid == target) {
                unsafe { invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8) };
            }
        }
    }
}

unsafe fn focus_clicked_input(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let Some(dpi) = with_active(|s| s.dpi) else {
        return;
    };
    for &(id, r) in &INPUT_FRAMES {
        if px >= scale_dpi(r.x, dpi)
            && px < scale_dpi(r.x + r.w, dpi)
            && py >= scale_dpi(r.y, dpi)
            && py < scale_dpi(r.y + r.h, dpi)
            && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) }
        {
            unsafe {
                let _ = SetFocus(Some(ctrl));
            }
            break;
        }
    }
}

pub(super) unsafe fn dialog_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint_dialog(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(ID_SAVE),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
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
            let id = unsafe { GetDlgCtrlID(ctrl) };
            let t = theme::current();
            let res = with_active(|s| {
                let (fg, bg, brush) = if (ID_SEC_LLM..=ID_SEC_INST).contains(&id) {
                    (t.text_secondary, t.window_bg, s.brushes.window_bg)
                } else if id == ID_UNIT_EVERY || id == ID_UNIT_MIN {
                    (t.text_secondary, t.card_bg, s.brushes.card_bg)
                } else {
                    (t.text_primary, t.card_bg, s.brushes.card_bg)
                };
                unsafe { ctlcolor_static(hdc, fg, bg, brush) }
            });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            let res = with_active(|s| unsafe { ctlcolor_edit(hdc, ctrl, &s.brushes) });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let res = with_active(|s| unsafe { ctlcolor_listbox(hdc, &s.brushes) });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_LBUTTONDOWN => {
            unsafe { focus_clicked_input(hwnd, lparam) };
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
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_REM_LIST || id == ID_INST_LIST {
                if notify == LBN_SETFOCUS {
                    update_focus_ring(hwnd, id, true);
                } else if notify == LBN_KILLFOCUS {
                    update_focus_ring(hwnd, id, false);
                }
                return LRESULT(0);
            }
            if INPUT_FRAMES.iter().any(|&(fid, _)| fid == id) {
                if notify == EN_SETFOCUS {
                    update_focus_ring(hwnd, id, true);
                } else if notify == EN_KILLFOCUS {
                    update_focus_ring(hwnd, id, false);
                }
                return LRESULT(0);
            }
            if notify != BN_CLICKED {
                return LRESULT(0);
            }
            match id {
                ID_REM_ADD => unsafe { handle_add_reminder(hwnd) },
                ID_REM_DEL => unsafe { handle_remove_reminder(hwnd) },
                ID_INST_NEW => {
                    with_active(|state| state.start_new_instance = true);
                }
                ID_INST_STOP => unsafe { handle_stop_instance(hwnd) },
                ID_SAVE => unsafe { handle_save(hwnd) },
                ID_CANCEL => {
                    with_active(|state| state.done = true);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_active(|state| state.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(super) unsafe fn read_text(hwnd: HWND, id: i32) -> String {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return String::new();
    };
    unsafe { crate::window_text(ctrl) }.trim().to_string()
}

pub(super) unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
        return false;
    };
    unsafe { SendMessageW(ctrl, BM_GETCHECK_MSG, None, None).0 as usize == BST_CHECKED_VAL }
}

unsafe fn handle_add_reminder(hwnd: HWND) {
    let text = unsafe { read_text(hwnd, ID_REM_TEXT) };
    let every = unsafe { read_text(hwnd, ID_REM_EVERY) }
        .parse::<u64>()
        .unwrap_or(0);
    if text.is_empty() || !(5..=1440).contains(&every) {
        return;
    }
    let window = unsafe { read_text(hwnd, ID_REM_WINDOW) };
    let (from, to) = match window.split_once('-') {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
            (Some(a.trim().to_string()), Some(b.trim().to_string()))
        }
        _ => (None, None),
    };
    let display = if let (Some(f), Some(t)) = (&from, &to) {
        format!("{text}  每 {every} 分钟  ({f}-{t})")
    } else {
        format!("{text}  每 {every} 分钟")
    };
    if let Ok(list) = unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) } {
        let w = to_wide(&display);
        unsafe {
            SendMessageW(
                list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_TEXT) } {
        let empty = to_wide("");
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(empty.as_ptr()));
        }
    }
    with_active(|state| {
        state.reminders.push(ReminderSlot::Added(NewReminder {
            text,
            every_minutes: every,
            from,
            to,
        }));
    });
}

unsafe fn handle_remove_reminder(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = with_active(|state| {
        if idx < state.reminders.len() {
            if let ReminderSlot::Existing(existing_id) = state.reminders.remove(idx) {
                state.remove_reminder_ids.push(existing_id);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        }
    }
}

unsafe fn handle_stop_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = with_active(|state| {
        if idx < state.instance_ids.len() {
            let id = state.instance_ids.remove(idx);
            if !state.stop_instance_ids.contains(&id) {
                state.stop_instance_ids.push(id);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        }
    }
}
