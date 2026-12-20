//! 设置面板的消息分发、自绘背景、焦点环、DPI 切换与提醒/实例/数据目录操作辅助函数。
//! 子模块导航：数据目录打开与选择 `data_dir`、模型列表获取与选择 `models`、Mod 管理 `mods`、自绘焦点环与 DPI 切换 `paint_and_dpi`、Token 用量展示 `token_usage`。

use whisker_render::ui::colorref;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{HDC, OPAQUE, SetBkColor, SetBkMode, SetTextColor};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;

use crate::ui::{
    DM_GETDEFID, SurfaceRole, WM_MOUSELEAVE_MSG, ctlcolor_btn, ctlcolor_edit, ctlcolor_listbox,
    ctlcolor_static, def_id_result, theme, widgets,
};

use super::controls::INPUT_FRAMES;
use super::instances::{
    handle_delete_instance, handle_rename_instance, handle_stop_instance,
    sync_selected_instance_name,
};
use super::reminders::{
    clear_rem_hint, handle_add_reminder, handle_prune_done_reminders, handle_remove_reminder,
    handle_toggle_reminder, sync_mode_ui,
};
use super::*;

mod data_dir;
mod models;
mod mods;
mod paint_and_dpi;
mod token_usage;
use data_dir::{handle_change_data_dir, handle_open_data_dir};
pub(super) use models::{
    clear_results as clear_model_results, model_cue_for_provider, url_cue_for_provider,
};
pub(super) use mods::{clear_results as clear_mod_results, populate_mods_card};
use paint_and_dpi::{
    handle_dpi_changed, handle_left_click, handle_sidebar_hover, handle_sidebar_leave,
    paint_dialog, paint_right_pane, update_focus_ring,
};
pub(super) use token_usage::populate_token_usage_card;

pub(super) unsafe extern "system" fn right_pane_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| unsafe { right_pane_proc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn right_pane_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint_right_pane(hwnd) };
            LRESULT(0)
        }
        WM_COMMAND | WM_DRAWITEM | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX
        | WM_CTLCOLORBTN => {
            if let Ok(parent) = unsafe { GetParent(hwnd) }
                && !parent.is_invalid()
            {
                return unsafe { SendMessageW(parent, msg, Some(wparam), Some(lparam)) };
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            if let Ok(parent) = unsafe { GetParent(hwnd) }
                && !parent.is_invalid()
            {
                let dpi = with_active(|s| s.dpi).unwrap_or(96);
                let px =
                    (lparam.0 & 0xFFFF) as i16 as i32 + scale_dpi(super::sidebar::SIDEBAR_W, dpi);
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let shifted = LPARAM(((py as u16 as usize) << 16 | (px as u16 as usize)) as isize);
                return unsafe { SendMessageW(parent, msg, Some(wparam), Some(shifted)) };
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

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
        WM_ENTERSIZEMOVE => {
            if with_active(|s| s.backdrop.is_win10_swca()).unwrap_or(false) {
                theme::set_win10_swca_drag_mode(hwnd, true);
            }
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            if with_active(|s| s.backdrop.is_win10_swca()).unwrap_or(false) {
                theme::set_win10_swca_drag_mode(hwnd, false);
            }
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
                if id == ID_DATA_DIR {
                    unsafe {
                        SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
                        SetBkColor(hdc, COLORREF(colorref(t.input_bg)));
                        SetBkMode(hdc, OPAQUE);
                    }
                    return LRESULT(s.brushes.input_bg.0 as isize);
                }
                let (fg, bg, brush) = if id == ID_PAGE_TITLE {
                    (t.text_primary, t.window_bg, s.brushes.window_bg)
                } else if (ID_SEC_REM..=ID_SEC_TOKEN).contains(&id) {
                    (t.text_primary, t.card_bg, s.brushes.card_bg)
                } else if id == ID_REM_HINT {
                    let fg = if s.rem_hint_is_error {
                        t.destructive
                    } else {
                        t.text_secondary
                    };
                    (fg, t.card_bg, s.brushes.card_bg)
                } else if id == ID_UNIT_EVERY
                    || id == ID_UNIT_MIN
                    || id == ID_UNIT_POMO_FOCUS
                    || id == ID_UNIT_POMO_BREAK
                    || id == ID_POMO_HINT
                    || id == ID_DATA_DIR_HINT
                    || id == ID_LLM_MODEL_HINT
                    || id == ID_MOD_HINT
                    || id == ID_TOKEN_NOTE
                {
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
        WM_CTLCOLORBTN => {
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            let res =
                with_active(|s| unsafe { ctlcolor_btn(ctrl, &s.brushes, SurfaceRole::Window) });
            res.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_MOUSEMOVE => {
            unsafe { handle_sidebar_hover(hwnd, lparam) };
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            unsafe { handle_sidebar_leave(hwnd) };
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            unsafe { handle_left_click(hwnd, lparam) };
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
        WM_MODELS_DONE => {
            unsafe { models::handle_models_done(hwnd) };
            LRESULT(0)
        }
        WM_MODS_DONE => {
            unsafe { mods::handle_mods_done(hwnd) };
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_LLM_PROVIDER && notify == CBN_SELCHANGE {
                unsafe { models::handle_provider_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_REM_MODE && notify == CBN_SELCHANGE {
                unsafe { sync_mode_ui(hwnd) };
                return LRESULT(0);
            }
            if id == ID_REM_LIST || id == ID_INST_LIST || id == ID_MOD_LIST {
                if notify == LBN_SETFOCUS {
                    update_focus_ring(hwnd, id, true);
                } else if notify == LBN_KILLFOCUS {
                    update_focus_ring(hwnd, id, false);
                } else if id == ID_INST_LIST && notify == LBN_SELCHANGE {
                    unsafe { sync_selected_instance_name(hwnd) };
                } else if id == ID_MOD_LIST && notify == LBN_SELCHANGE {
                    unsafe { mods::sync_selection(hwnd) };
                }
                return LRESULT(0);
            }
            if INPUT_FRAMES.iter().any(|&(fid, _, _)| fid == id) {
                if notify == EN_SETFOCUS {
                    update_focus_ring(hwnd, id, true);
                } else if notify == EN_KILLFOCUS {
                    update_focus_ring(hwnd, id, false);
                } else if notify == EN_CHANGE
                    && matches!(
                        id,
                        ID_REM_TEXT | ID_REM_EVERY | ID_REM_WINDOW | ID_REM_AT | ID_REM_DAYS
                    )
                {
                    unsafe { clear_rem_hint(hwnd) };
                }
                return LRESULT(0);
            }
            if notify != BN_CLICKED {
                return LRESULT(0);
            }
            match id {
                ID_LLM_MODEL_FETCH => unsafe { models::handle_fetch_models(hwnd) },
                ID_LLM_MODEL_PICK => unsafe { models::handle_pick_model(hwnd) },
                ID_DATA_DIR_OPEN => unsafe { handle_open_data_dir(hwnd) },
                ID_DATA_DIR_CHANGE => unsafe { handle_change_data_dir(hwnd) },
                ID_REM_ADD => unsafe { handle_add_reminder(hwnd) },
                ID_REM_DEL => unsafe { handle_remove_reminder(hwnd) },
                ID_REM_TOGGLE => unsafe { handle_toggle_reminder(hwnd) },
                ID_REM_PRUNE => unsafe { handle_prune_done_reminders(hwnd) },
                ID_INST_NEW => {
                    with_active(|state| state.start_new_instance = true);
                }
                ID_INST_STOP => unsafe { handle_stop_instance(hwnd) },
                ID_INST_DEL => unsafe { handle_delete_instance(hwnd) },
                ID_INST_RENAME => unsafe { handle_rename_instance(hwnd) },
                ID_MOD_TOGGLE => unsafe { mods::handle_toggle(hwnd) },
                ID_MOD_RELOAD => unsafe { mods::handle_reload(hwnd) },
                ID_MOD_IMPORT => unsafe { mods::handle_import(hwnd) },
                ID_MOD_UNINSTALL => unsafe { mods::handle_uninstall(hwnd) },
                ID_TOKEN_REFRESH => unsafe { token_usage::handle_refresh(hwnd) },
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
    let Ok(ctrl) = (unsafe { dlg_item(hwnd, id) }) else {
        return String::new();
    };
    unsafe { crate::window_text(ctrl) }.trim().to_string()
}

pub(super) unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let Ok(ctrl) = (unsafe { dlg_item(hwnd, id) }) else {
        return false;
    };
    unsafe { SendMessageW(ctrl, BM_GETCHECK_MSG, None, None).0 as usize == BST_CHECKED_VAL }
}
