//! 设置面板模型列表异步拉取的回传槽、输入框占位文案与控件状态辅助。

use std::sync::Mutex;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows::core::PCWSTR;

use crate::to_wide;

use super::super::{ID_LLM_MODEL_FETCH, ID_LLM_MODEL_HINT, ID_LLM_MODEL_PICK};

pub(super) struct ModelFetchResult {
    pub(super) session_id: u64,
    pub(super) seq: u64,
    pub(super) outcome: Result<Vec<String>, String>,
}

pub(super) static LATEST_RESULT: Mutex<Option<ModelFetchResult>> = Mutex::new(None);

/// 清空跨线程回传槽，防止上一轮设置面板的迟到结果泄漏或串入新会话。
pub(in crate::settings_dialog) fn clear_results() {
    if let Ok(mut guard) = LATEST_RESULT.lock() {
        *guard = None;
    }
}

pub(in crate::settings_dialog) const fn model_cue_for_provider(idx: usize) -> &'static str {
    match idx {
        0 => "留空默认 deepseek-flash",
        1 => "留空默认 glm-5.4",
        _ => "例如 gpt-4o-mini",
    }
}

pub(in crate::settings_dialog) const fn url_cue_for_provider(idx: usize) -> &'static str {
    if idx == 2 {
        "https://..."
    } else {
        "留空用默认地址"
    }
}

pub(super) unsafe fn set_hint(hwnd: HWND, text: &str) {
    if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_MODEL_HINT) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

pub(super) unsafe fn sync_buttons(hwnd: HWND, loading: bool, has_models: bool) {
    if let Some(fetch_btn) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_MODEL_FETCH) } {
        let label = to_wide(if loading { "获取中…" } else { "获取" });
        unsafe {
            let _ = SetWindowTextW(fetch_btn, PCWSTR(label.as_ptr()));
            let _ = EnableWindow(fetch_btn, !loading);
        }
    }
    if let Some(pick_btn) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_MODEL_PICK) } {
        unsafe {
            let _ = EnableWindow(pick_btn, has_models && !loading);
        }
    }
}
