//! 首次开箱召唤幕的模型列表拉取、选择器弹窗与服务商切换逻辑。

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};

use crate::ui::{invalidate_logical, model_picker, segmented, set_cue_banner};

use super::super::super::call_layout::{call_footer, model_row};
use super::super::super::controls::{
    apply_layout, model_cue_for_planet, show_custom_fields, snapshot_handles, sync_model_buttons,
};
use super::super::super::*;
use super::super::refresh_call_backdrop;
use super::{get_text, planet_name, push_action};

pub(super) fn handle_fetch_models(hwnd: HWND) {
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

pub(super) fn handle_pick_model(hwnd: HWND) {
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

pub(super) fn handle_planet_change(hwnd: HWND) {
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
