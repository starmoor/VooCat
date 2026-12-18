//! 首次开箱输入浮窗的命令分派、焦点环更新、服务商切换与外链打开。

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};

use crate::ui::{invalidate_logical, model_picker, segmented, set_cue_banner};

use whisker_core::stats::BREEDS;

use super::super::call_layout::{KEY_INPUT, Rect2, URL_INPUT, call_footer, model_row};
use super::super::controls::{
    apply_layout, model_cue_for_planet, show_custom_fields, snapshot_handles, sync_model_buttons,
};
use super::super::note_layout::{
    NOTE_AGE_INPUT, NOTE_BREED_BTN, breed_button_label, format_age_tenths, parse_age_tenths,
    parse_age_tenths_clamped,
};
use super::super::*;
use super::refresh_call_backdrop;

fn get_text(hwnd: HWND) -> String {
    // SAFETY: 读取同进程控件文本。
    unsafe { crate::window_text(hwnd) }
}

pub(super) fn push_action(action: OnboardUiAction) {
    let _ = ACTIONS.try_with(|q| q.try_borrow_mut().map(|mut g| g.push(action)));
}

const fn planet_name(sel: usize) -> &'static str {
    match sel {
        0 => "deepseek",
        1 => "glm",
        2 => "custom",
        _ => "deepseek",
    }
}

fn open_console_url(sel: usize) {
    let url = match sel {
        0 => "https://platform.deepseek.com/api_keys",
        1 => "https://open.bigmodel.cn/usercenter/apikeys",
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

fn input_rect_for_id(id: i32, custom: bool) -> Option<Rect2> {
    match id {
        ID_NOTE_AGE_EDIT => Some(NOTE_AGE_INPUT),
        ID_KEY_EDIT => Some(KEY_INPUT),
        ID_URL_EDIT => Some(URL_INPUT),
        ID_MODEL_EDIT => Some(model_row(custom).input),
        _ => None,
    }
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
        (prev != next).then_some((w.dpi, w.custom, prev, next))
    })
    .flatten();
    if let Some((dpi, custom, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(r) = input_rect_for_id(target, custom) {
                unsafe { invalidate_logical(hwnd, dpi, r.x - 5, r.y - 5, r.w + 10, r.h + 10) };
            }
        }
    }
}

pub(super) fn handle_command(hwnd: HWND, id: i32, code: u32) {
    if matches!(
        id,
        ID_NOTE_AGE_EDIT | ID_KEY_EDIT | ID_URL_EDIT | ID_MODEL_EDIT
    ) {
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
                    let sel = unsafe { segmented::get_sel(seg) };
                    push_action(OnboardUiAction::CallSubmit {
                        planet: planet_name(sel).to_string(),
                        key: get_text(key_edit),
                        base_url: get_text(url_edit),
                        model: get_text(model_edit),
                    });
                }
            }
            Some(ActiveKind::Package) => handle_note_age_blur(),
            None => {}
        },
        x if x == IDCANCEL.0 && code == BN_CLICKED => match kind {
            Some(ActiveKind::Nameplate) => push_action(OnboardUiAction::NameSkip),
            Some(ActiveKind::Call) => push_action(OnboardUiAction::CallSkip),
            Some(ActiveKind::Package) | None => {}
        },
        ID_NOTE_SHUFFLE_BTN if code == BN_CLICKED => push_action(OnboardUiAction::NoteShuffle),
        ID_NOTE_BREED_BTN if code == BN_CLICKED => handle_pick_breed(hwnd),
        ID_NOTE_AGE_EDIT if code == EN_CHANGE => handle_note_age_change(),
        ID_NOTE_AGE_EDIT if code == EN_KILLFOCUS => handle_note_age_blur(),
        ID_PLANET_SEG if code == CBN_SELCHANGE => handle_planet_change(hwnd),
        ID_MODEL_FETCH_BTN if code == BN_CLICKED => handle_fetch_models(hwnd),
        ID_MODEL_PICK_BTN if code == BN_CLICKED => handle_pick_model(hwnd),
        ID_CONSOLE_BTN if code == BN_CLICKED => {
            if let Some(seg) = with_window(|w| w.planet_seg) {
                open_console_url(unsafe { segmented::get_sel(seg) });
            }
        }
        ID_CALL_KEEP if code == BN_CLICKED => push_action(OnboardUiAction::CallKeep),
        _ => {}
    }
}

fn handle_pick_breed(hwnd: HWND) {
    let snap =
        with_window(|w| (w.kind == ActiveKind::Package).then_some((w.dpi, w.note_breed_idx)))
            .flatten();
    let Some((dpi, cur_idx)) = snap else {
        return;
    };
    let mut tl = POINT {
        x: scale_dpi(NOTE_BREED_BTN.x, dpi),
        y: scale_dpi(NOTE_BREED_BTN.y, dpi),
    };
    let mut br = POINT {
        x: scale_dpi(NOTE_BREED_BTN.x + NOTE_BREED_BTN.w, dpi),
        y: scale_dpi(NOTE_BREED_BTN.y + NOTE_BREED_BTN.h, dpi),
    };
    // SAFETY: `hwnd` 为当前 UI 线程有效浮窗句柄。
    unsafe {
        let _ = ClientToScreen(hwnd, &mut tl);
        let _ = ClientToScreen(hwnd, &mut br);
    }
    let anchor = RECT {
        left: tl.x,
        top: tl.y,
        right: br.x,
        bottom: br.y,
    };
    let labels: Vec<String> = BREEDS.iter().map(|b| b.short_label().to_string()).collect();
    let current = labels.get(cur_idx).map(String::as_str).unwrap_or("");
    if let Some(idx) = model_picker::popup(hwnd, anchor, &labels, current)
        && let Some(breed) = BREEDS.get(idx).copied()
    {
        let btn_text = breed_button_label(breed.short_label(), idx);
        // 模态弹窗期间窗口可能已切幕、销毁或同步新月龄，返回后重新校验阶段并读取最新按钮句柄与月龄。
        let applied = with_window_mut(|w| {
            if w.kind != ActiveKind::Package {
                return None;
            }
            w.note_breed_idx = idx;
            w.note_breed_label.clone_from(&btn_text);
            Some((w.note_breed_btn, w.note_age_tenths))
        })
        .flatten();
        let Some((btn, age_tenths)) = applied else {
            return;
        };
        if !btn.is_invalid() {
            let wide = to_wide(&btn_text);
            // SAFETY: `with_window_mut` 已返回，调用 Win32 前 `RefCell` 借用已释放；`btn` 为当前 `Package` 幕最新句柄。
            unsafe {
                let _ = SetWindowTextW(btn, PCWSTR(wide.as_ptr()));
                let _ = InvalidateRect(Some(btn), None, false);
            }
        }
        push_action(OnboardUiAction::NoteSet {
            breed: breed.as_str().to_string(),
            age_tenths,
        });
    }
}

fn handle_note_age_change() {
    let snap = with_window(|w| {
        (w.kind == ActiveKind::Package && !w.note_syncing_age).then_some((
            w.note_age_edit,
            w.note_breed_idx,
            w.note_age_tenths,
        ))
    })
    .flatten();
    let Some((edit, breed_idx, cur_tenths)) = snap else {
        return;
    };
    if edit.is_invalid() {
        return;
    }
    let text = get_text(edit);
    if let Some(tenths) = parse_age_tenths(&text)
        && tenths != cur_tenths
    {
        let _ = with_window_mut(|w| w.note_age_tenths = tenths);
        let breed = BREEDS.get(breed_idx).copied().unwrap_or_default();
        push_action(OnboardUiAction::NoteSet {
            breed: breed.as_str().to_string(),
            age_tenths: tenths,
        });
    }
}

fn handle_note_age_blur() {
    let snap = with_window(|w| {
        (w.kind == ActiveKind::Package && !w.note_syncing_age).then_some((
            w.note_age_edit,
            w.note_breed_idx,
            w.note_age_tenths,
        ))
    })
    .flatten();
    let Some((edit, breed_idx, cur_tenths)) = snap else {
        return;
    };
    if edit.is_invalid() {
        return;
    }
    let text = get_text(edit);
    let target = parse_age_tenths_clamped(&text).unwrap_or(cur_tenths);
    if target != cur_tenths {
        let _ = with_window_mut(|w| w.note_age_tenths = target);
        let breed = BREEDS.get(breed_idx).copied().unwrap_or_default();
        push_action(OnboardUiAction::NoteSet {
            breed: breed.as_str().to_string(),
            age_tenths: target,
        });
    }
    let formatted = format_age_tenths(target);
    if text.trim() != formatted {
        set_note_age_text(edit, &formatted);
    }
}

fn handle_fetch_models(hwnd: HWND) {
    let snap = with_window_mut(|w| {
        if w.kind != ActiveKind::Call || w.last_busy || w.models_loading {
            return None;
        }
        w.models_loading = true;
        w.model_hint = "正在获取模型列表…".to_string();
        Some((
            w.planet_seg,
            w.key_edit,
            w.url_edit,
            w.model_pick_btn,
            w.model_fetch_btn,
            w.dpi,
            call_footer(w.custom).hint,
            !w.models.is_empty(),
        ))
    })
    .flatten();
    let Some((seg, key_edit, url_edit, pick_btn, fetch_btn, dpi, hint_r, has_models)) = snap else {
        return;
    };
    unsafe {
        sync_model_buttons(pick_btn, fetch_btn, true, true, has_models);
        invalidate_logical(hwnd, dpi, hint_r.x, hint_r.y, hint_r.w, hint_r.h);
    }
    let sel = unsafe { segmented::get_sel(seg) };
    let base_url = if sel == 2 {
        get_text(url_edit)
    } else {
        String::new()
    };
    push_action(OnboardUiAction::CallFetchModels {
        planet: planet_name(sel).to_string(),
        key: get_text(key_edit),
        base_url,
    });
}

fn handle_pick_model(hwnd: HWND) {
    const EM_SETSEL_MSG: u32 = 0x00B1;
    let snap = with_window(|w| {
        if w.kind != ActiveKind::Call || w.models_loading || w.models.is_empty() {
            return None;
        }
        Some((w.dpi, w.custom, w.model_edit, w.models.clone()))
    })
    .flatten();
    let Some((dpi, custom, model_edit, models)) = snap else {
        return;
    };
    let mrow = model_row(custom);
    let mut tl = POINT {
        x: scale_dpi(mrow.input.x, dpi),
        y: scale_dpi(mrow.input.y, dpi),
    };
    let mut br_pt = POINT {
        x: scale_dpi(mrow.pick_btn.x + mrow.pick_btn.w, dpi),
        y: scale_dpi(mrow.input.y + mrow.input.h, dpi),
    };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut tl);
        let _ = ClientToScreen(hwnd, &mut br_pt);
    }
    let anchor = RECT {
        left: tl.x,
        top: tl.y,
        right: br_pt.x,
        bottom: br_pt.y,
    };
    let current = get_text(model_edit);
    if let Some(idx) = model_picker::popup(hwnd, anchor, &models, &current)
        && let Some(chosen) = models.get(idx)
    {
        let wide = to_wide(chosen);
        let len = wide.len().saturating_sub(1);
        unsafe {
            let _ = SetWindowTextW(model_edit, PCWSTR(wide.as_ptr()));
            let _ = SetFocus(Some(model_edit));
            SendMessageW(
                model_edit,
                EM_SETSEL_MSG,
                Some(WPARAM(len)),
                Some(LPARAM(len as isize)),
            );
        }
    }
}

fn handle_planet_change(hwnd: HWND) {
    let Some(seg) = with_window(|w| w.planet_seg) else {
        return;
    };
    let sel = unsafe { segmented::get_sel(seg) };
    let custom = sel == 2;
    let updated = with_window_mut(|w| {
        if w.planet_sel == sel {
            return None;
        }
        let custom_changed = w.custom != custom;
        w.planet_sel = sel;
        w.custom = custom;
        w.models.clear();
        w.models_loading = false;
        w.model_hint.clear();
        if custom_changed {
            w.backdrop = None;
            w.last_call_frame = None;
        }
        Some((w.dpi, w.last_busy, custom_changed, snapshot_handles(w)))
    })
    .flatten();
    if let Some((dpi, busy, custom_changed, handles)) = updated {
        unsafe {
            set_cue_banner(handles.model_edit, model_cue_for_planet(sel));
            sync_model_buttons(
                handles.model_pick_btn,
                handles.model_fetch_btn,
                busy,
                false,
                false,
            );
        }
        push_action(OnboardUiAction::CallPlanetChanged);
        if custom_changed {
            unsafe {
                show_custom_fields(handles.console_btn, handles.url_edit, custom);
                apply_layout(&handles, dpi, None);
                let mut wr = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wr);
                let (cw, ch) = client_size(ActiveKind::Call, custom);
                let (ow, oh) =
                    outer_size_for_client(cw, ch, WIN_STYLE, win_ex_style(ActiveKind::Call), dpi);
                let work = work_area_for_point(wr.left, wr.bottom);
                let (nx, ny) = clamp_to_work(wr.left, wr.bottom.saturating_sub(oh), ow, oh, work);
                let _ = SetWindowPos(hwnd, None, nx, ny, ow, oh, SWP_NOZORDER | SWP_NOACTIVATE);
                apply_call_round_region(hwnd, ow, oh, dpi);
                refresh_call_backdrop(hwnd);
            }
        } else {
            let hr = call_footer(custom).hint;
            unsafe { invalidate_logical(hwnd, dpi, hr.x, hr.y, hr.w, hr.h) };
        }
    }
}
