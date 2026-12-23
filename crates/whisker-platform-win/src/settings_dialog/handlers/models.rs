//! 设置面板大模型列表的后台线程异步拉取、序号防串台、供应商切换清理与下拉选择交互。

use std::{sync::atomic::Ordering, thread};

use whisker_platform::settings::{ModelListRequest, model_fetcher};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{model_picker, scale_dpi, segmented, set_cue_banner},
};

use super::super::controls::{R_MODEL, R_MODEL_PICK};
use super::super::{
    ID_LLM_BASE_URL, ID_LLM_KEY, ID_LLM_MODEL, ID_LLM_PROVIDER, SETTINGS_HWND, WM_MODELS_DONE,
    resolve_provider, with_active,
};
use super::read_text;

mod state;
use state::{LATEST_RESULT, ModelFetchResult, set_hint, sync_buttons};
pub(in crate::settings_dialog) use state::{
    clear_results, model_cue_for_provider, url_cue_for_provider,
};

pub(super) unsafe fn handle_provider_change(hwnd: HWND) {
    let sel = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_PROVIDER) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(0);
    let changed = with_active(|s| {
        if s.provider_sel == sel {
            return false;
        }
        s.provider_sel = sel;
        s.model_fetch_seq = s.model_fetch_seq.wrapping_add(1).max(1);
        s.model_fetching = false;
        s.models.clear();
        true
    })
    .unwrap_or(false);
    if !changed {
        return;
    }
    clear_results();
    unsafe {
        if let Some(edit) = crate::settings_dialog::get_ctrl(hwnd, ID_LLM_MODEL) {
            set_cue_banner(edit, model_cue_for_provider(sel));
        }
        if let Some(url_edit) = crate::settings_dialog::get_ctrl(hwnd, ID_LLM_BASE_URL) {
            set_cue_banner(url_edit, url_cue_for_provider(sel));
        }
        set_hint(hwnd, "");
        sync_buttons(hwnd, false, false);
    }
}

pub(super) unsafe fn handle_fetch_models(hwnd: HWND) {
    let Some(fetcher) = model_fetcher() else {
        unsafe { set_hint(hwnd, "当前暂不支持获取模型列表，请手动输入") };
        return;
    };
    let provider_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_PROVIDER) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(0);
    let base_url = unsafe { read_text(hwnd, ID_LLM_BASE_URL) };
    let api_key = unsafe { read_text(hwnd, ID_LLM_KEY) };

    let started = with_active(|s| {
        if s.model_fetching {
            return None;
        }
        s.model_fetch_seq = s.model_fetch_seq.wrapping_add(1).max(1);
        s.model_fetching = true;
        let provider = resolve_provider(provider_idx, &s.initial_llm_provider);
        Some((
            s.session_id,
            s.model_fetch_seq,
            provider,
            !s.models.is_empty(),
        ))
    })
    .flatten();
    let Some((session_id, seq, provider, has_models)) = started else {
        return;
    };

    unsafe {
        set_hint(hwnd, "正在获取模型列表…");
        sync_buttons(hwnd, true, has_models);
    }

    let req = ModelListRequest {
        provider,
        base_url,
        api_key,
    };
    let target_raw = hwnd.0 as isize;
    let spawn_res = thread::Builder::new()
        .name("voocat-settings-models".into())
        .spawn(move || {
            let outcome = fetcher(req);
            if SETTINGS_HWND.load(Ordering::Acquire) != target_raw {
                return;
            }
            if let Ok(mut guard) = LATEST_RESULT.lock() {
                let newer = guard
                    .as_ref()
                    .is_none_or(|prev| (session_id, seq) >= (prev.session_id, prev.seq));
                if newer {
                    *guard = Some(ModelFetchResult {
                        session_id,
                        seq,
                        outcome,
                    });
                }
            }
            if SETTINGS_HWND.load(Ordering::Acquire) == target_raw {
                let target = HWND(target_raw as *mut core::ffi::c_void);
                // SAFETY: 不传裸指针，仅投递无负载通知消息唤醒设置面板读取 `LATEST_RESULT`。
                unsafe {
                    let _ = PostMessageW(Some(target), WM_MODELS_DONE, WPARAM(0), LPARAM(0));
                }
            }
        });
    if spawn_res.is_err() {
        let has_models = with_active(|s| {
            if s.session_id == session_id && s.model_fetch_seq == seq {
                s.model_fetching = false;
            }
            !s.models.is_empty()
        })
        .unwrap_or(false);
        unsafe {
            set_hint(hwnd, "启动后台线程失败，请手动输入");
            sync_buttons(hwnd, false, has_models);
        }
    }
}

pub(super) unsafe fn handle_models_done(hwnd: HWND) {
    let Some(res) = LATEST_RESULT.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };
    let applied = with_active(|s| {
        if s.session_id != res.session_id || s.model_fetch_seq != res.seq {
            return None;
        }
        s.model_fetching = false;
        let hint = match res.outcome {
            Ok(models) if models.is_empty() => {
                s.models.clear();
                "未返回可用模型，请手动输入".to_string()
            }
            Ok(models) => {
                let count = models.len();
                s.models = models;
                format!("已获取 {count} 个模型，可下拉选择或手动输入")
            }
            Err(msg) => {
                s.models.clear();
                msg
            }
        };
        Some((hint, !s.models.is_empty()))
    })
    .flatten();
    if let Some((hint, has_models)) = applied {
        unsafe {
            set_hint(hwnd, &hint);
            sync_buttons(hwnd, false, has_models);
        }
    }
}

pub(super) unsafe fn handle_pick_model(hwnd: HWND) {
    const EM_SETSEL_MSG: u32 = 0x00B1;
    let current = unsafe { read_text(hwnd, ID_LLM_MODEL) };
    let snap = with_active(|s| {
        if s.model_fetching || s.models.is_empty() {
            return None;
        }
        Some((s.dpi, s.models.clone()))
    })
    .flatten();
    let Some((dpi, models)) = snap else {
        return;
    };
    let mut tl = POINT {
        x: scale_dpi(R_MODEL.x, dpi),
        y: scale_dpi(R_MODEL.y, dpi),
    };
    let mut br_pt = POINT {
        x: scale_dpi(R_MODEL_PICK.x + R_MODEL_PICK.w, dpi),
        y: scale_dpi(R_MODEL.y + R_MODEL.h, dpi),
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
    if let Some(idx) = model_picker::popup(hwnd, anchor, &models, &current)
        && let Some(chosen) = models.get(idx)
        && let Some(edit) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_MODEL) }
    {
        let wide = to_wide(chosen);
        let len = wide.len().saturating_sub(1);
        unsafe {
            let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
            let _ = SetFocus(Some(edit));
            SendMessageW(
                edit,
                EM_SETSEL_MSG,
                Some(WPARAM(len)),
                Some(LPARAM(len as isize)),
            );
        }
    }
}
