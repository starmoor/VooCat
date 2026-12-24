//! 设置面板的消息分发、自绘背景、焦点环、DPI 切换与提醒/实例/数据目录操作辅助函数。
//! 子模块导航：数据目录打开与选择 `data_dir`、界面字体实时对比 `font_tuning`、模型列表获取与选择 `models`、Mod 管理 `mods`、自绘焦点环与 DPI 切换 `paint_and_dpi`、Token 用量展示 `token_usage`、软件更新 `update`。

use whisker_render::ui::colorref;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    HDC, InvalidateRect, OPAQUE, SetBkColor, SetBkMode, SetTextColor,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows::core::PCWSTR;

use crate::ui::{
    DM_GETDEFID, SurfaceRole, WM_MOUSELEAVE_MSG, ctlcolor_btn, ctlcolor_edit, ctlcolor_listbox,
    ctlcolor_static, def_id_result, theme, widgets,
};

use super::controls::INPUT_FRAMES;
use super::focus_rem::{POMO_PILL_SPEC, match_pomo_preset};
use super::instances::{
    handle_delete_instance, handle_rename_instance, handle_stop_instance,
    sync_selected_instance_name,
};
use super::reminders::{
    clear_rem_hint, handle_add_reminder, handle_prune_done_reminders, sync_mode_ui,
};
use super::*;

mod data_dir;
mod font_tuning;
mod models;
mod mods;
mod paint_and_dpi;
mod token_usage;
mod update;
use data_dir::{handle_change_data_dir, handle_open_data_dir};
pub(super) use font_tuning::{clear_choices as clear_font_choices, populate_font_tuning_card};
pub(super) use models::{
    clear_results as clear_model_results, model_cue_for_provider, url_cue_for_provider,
};
pub(super) use mods::{clear_results as clear_mod_results, populate_mods_card};
use paint_and_dpi::{
    handle_dpi_changed, handle_left_click, handle_mouse_wheel, handle_sidebar_hover,
    handle_sidebar_leave, paint_dialog, update_focus_ring,
};
pub(super) use paint_and_dpi::{intercept_wheel, pane_handler};
pub(super) use token_usage::populate_token_usage_card;
pub(super) use update::{
    clear_results as clear_update_results, populate_update_card, save_update_config,
};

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
                if id == ID_DATA_DIR || id == ID_UPDATE_NOTES {
                    unsafe {
                        SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
                        SetBkColor(hdc, COLORREF(colorref(t.input_bg)));
                        SetBkMode(hdc, OPAQUE);
                    }
                    return LRESULT(s.brushes.input_bg.0 as isize);
                }
                let (fg, bg, brush) = if id == ID_PAGE_TITLE {
                    (t.text_primary, t.window_bg, s.brushes.window_bg)
                } else if (ID_SEC_REM..=ID_SEC_MENU_TUNE).contains(&id)
                    || id == ID_SEC_UPDATE
                    || id == ID_SEC_UPDATE_NOTES
                {
                    (t.text_primary, t.card_bg, s.brushes.card_bg)
                } else if id == ID_REM_HINT {
                    let fg = if s.rem_hint_is_error {
                        t.destructive
                    } else {
                        t.text_secondary
                    };
                    (fg, t.card_bg, s.brushes.card_bg)
                } else if id == ID_BEDTIME_HINT {
                    let fg = if s.bedtime_hint_is_error {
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
                    || id == ID_UI_FONT_PREVIEW_SUB
                    || id == ID_UPDATE_URL_HINT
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
        WM_SIZE => {
            unsafe { super::controls::sync_host_layout(hwnd) };
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if let Some((ow, min_h, max_h)) =
                with_active(|s| (s.outer_w, s.min_outer_h, s.max_outer_h))
                && lparam.0 != 0
            {
                let mmi = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = ow;
                mmi.ptMaxTrackSize.x = ow;
                mmi.ptMinTrackSize.y = min_h;
                mmi.ptMaxTrackSize.y = max_h;
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEWHEEL => {
            unsafe { handle_mouse_wheel(hwnd, wparam, lparam) };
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
        WM_UPDATE_DONE => {
            unsafe { update::handle_update_done(hwnd) };
            LRESULT(0)
        }
        WM_UPDATE_PROGRESS => {
            unsafe { update::handle_update_progress(hwnd) };
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if matches!(id, ID_UI_COLOR_MODE | ID_UI_THEME) && notify == CBN_SELCHANGE {
                let mode_idx = unsafe { get_ctrl(hwnd, ID_UI_COLOR_MODE) }
                    .map(|ctrl| unsafe { crate::ui::segmented::get_sel(ctrl) })
                    .unwrap_or(0);
                let style_idx = unsafe { get_ctrl(hwnd, ID_UI_THEME) }
                    .map(|ctrl| unsafe { crate::ui::segmented::get_sel(ctrl) })
                    .unwrap_or(0);
                let mode = whisker_render::ui::ColorMode::ALL
                    .get(mode_idx)
                    .copied()
                    .unwrap_or(whisker_render::ui::ColorMode::System);
                let style = whisker_render::ui::ThemeStyle::ALL
                    .get(style_idx)
                    .copied()
                    .unwrap_or(whisker_render::ui::ThemeStyle::Modern);
                let _ = theme::set_spec(whisker_render::ui::UiThemeSpec::new(style, mode));
                refresh_appearance(false);
                unsafe { super::save::emit_live_patch(hwnd) };
                return LRESULT(0);
            }
            if matches!(
                id,
                ID_WANDER
                    | ID_BUBBLE_SKIN
                    | ID_SHADOW_STYLE
                    | ID_PET_SCALE
                    | ID_ACCESSORY
                    | ID_WEATHER_MODE
                    | ID_WEATHER_MANUAL
                    | ID_VOLUME
                    | ID_AMBIENT_SOUND
                    | ID_AMBIENT_VOL
            ) && notify == CBN_SELCHANGE
            {
                unsafe { super::save::emit_live_patch(hwnd) };
                return LRESULT(0);
            }
            if id == ID_UI_FONT && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_font_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_UI_FONT_SIZE && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_size_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_UI_FONT_WEIGHT && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_weight_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_MENU_FONT_SIZE && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_menu_font_size_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_MENU_ITEM_RATIO && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_menu_item_ratio_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_MENU_TEXT_OFFSET && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_menu_text_offset_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_MENU_EMBOLDEN && notify == CBN_SELCHANGE {
                unsafe { font_tuning::handle_menu_embolden_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_LLM_PROVIDER && notify == CBN_SELCHANGE {
                unsafe { models::handle_provider_change(hwnd) };
                return LRESULT(0);
            }
            if id == ID_REM_MODE && notify == CBN_SELCHANGE {
                unsafe { sync_mode_ui(hwnd) };
                return LRESULT(0);
            }
            if id == ID_INST_LIST || id == ID_MOD_LIST {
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
                    if matches!(id, ID_WEATHER_CITY | ID_POMO_FOCUS | ID_POMO_BREAK) {
                        unsafe { super::save::emit_live_patch(hwnd) };
                    }
                } else if notify == EN_CHANGE
                    && matches!(id, ID_REM_TEXT | ID_REM_EVERY | ID_REM_WINDOW | ID_REM_AT)
                {
                    unsafe { clear_rem_hint(hwnd) };
                } else if notify == EN_CHANGE && matches!(id, ID_POMO_FOCUS | ID_POMO_BREAK) {
                    let f = unsafe { read_text(hwnd, ID_POMO_FOCUS) }
                        .parse::<u16>()
                        .unwrap_or(0);
                    let b = unsafe { read_text(hwnd, ID_POMO_BREAK) }
                        .parse::<u16>()
                        .unwrap_or(0);
                    let preset = match_pomo_preset(f, b);
                    if let Some(dpi) = with_active(|s| {
                        let changed = s.pomo_preset != preset;
                        s.pomo_preset = preset;
                        changed.then_some(s.dpi)
                    })
                    .flatten()
                    {
                        let r = POMO_PILL_SPEC.rect;
                        unsafe {
                            invalidate_page_rect(
                                dpi,
                                r.x.floor() as i32,
                                r.y.floor() as i32,
                                r.w.ceil() as i32,
                                r.h.ceil() as i32,
                            );
                        }
                    }
                } else if notify == EN_CHANGE && id == ID_BEDTIME {
                    let was_err = with_active(|s| {
                        let prev = s.bedtime_hint_is_error;
                        s.bedtime_hint_is_error = false;
                        prev
                    })
                    .unwrap_or(false);
                    if was_err && let Some(ctrl) = unsafe { get_ctrl(hwnd, ID_BEDTIME_HINT) } {
                        let w = to_wide("HH:MM（留空关闭）");
                        unsafe {
                            let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                            let _ = InvalidateRect(Some(ctrl), None, true);
                        }
                    }
                }
                return LRESULT(0);
            }
            if notify != BN_CLICKED {
                return LRESULT(0);
            }
            match id {
                ID_DND
                | ID_AUTOSTART
                | ID_MOONLIGHT_TINT
                | ID_ACC_STRAW_HAT
                | ID_ACC_STAR_CLIP
                | ID_ACC_GLASSES
                | ID_MUTED
                | ID_AMBIENT_FOLLOW_POMO
                | ID_SHOW_DEBUG_MENU => unsafe { super::save::emit_live_patch(hwnd) },
                ID_LLM_MODEL_FETCH => unsafe { models::handle_fetch_models(hwnd) },
                ID_LLM_MODEL_PICK => unsafe { models::handle_pick_model(hwnd) },
                ID_DATA_DIR_OPEN => unsafe { handle_open_data_dir(hwnd) },
                ID_DATA_DIR_CHANGE => unsafe { handle_change_data_dir(hwnd) },
                ID_UI_FONT_COPY => unsafe { font_tuning::handle_font_copy(hwnd) },
                ID_UI_FONT_RESET => unsafe { font_tuning::handle_font_reset(hwnd) },
                ID_REM_ADD => unsafe { handle_add_reminder(hwnd) },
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
                ID_UPDATE_CHECK => unsafe { update::handle_check_updates(hwnd) },
                ID_UPDATE_INSTALL => unsafe { update::handle_install_update(hwnd) },
                ID_UPDATE_OPEN_PAGE => unsafe { update::handle_open_release_page(hwnd) },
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
    let Some(ctrl) = (unsafe { get_ctrl(hwnd, id) }) else {
        return String::new();
    };
    unsafe { crate::window_text(ctrl) }.trim().to_string()
}

pub(super) unsafe fn is_checked(hwnd: HWND, id: i32) -> bool {
    let Some(ctrl) = (unsafe { get_ctrl(hwnd, id) }) else {
        return false;
    };
    unsafe { SendMessageW(ctrl, BM_GETCHECK_MSG, None, None).0 as usize == BST_CHECKED_VAL }
}
