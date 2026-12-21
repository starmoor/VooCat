//! 首次开箱输入浮窗的线程局部状态、句柄归属判断与动作队列管理。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_platform::onboard::OnboardUiAction;
use whisker_render::frame::Frame;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GetAncestor, IsDialogMessageW, IsWindow, MSG,
};

use crate::ui::{UiBrushes, UiFonts};

use super::ActiveKind;
use super::window::{CallInputBrush, ColorKeyBrush, TitleFont};

pub(super) static ONBOARD_HWND: AtomicIsize = AtomicIsize::new(0);

pub(super) struct OnboardWindow {
    pub(super) hwnd: HWND,
    pub(super) dpi: i32,
    pub(super) fonts: UiFonts,
    pub(super) title_font: TitleFont,
    pub(super) brushes: UiBrushes,
    pub(super) call_input_brush: CallInputBrush,
    pub(super) key_brush: ColorKeyBrush,
    pub(super) acrylic: bool,
    pub(super) backdrop: Option<Frame>,
    pub(super) last_call_frame: Option<Frame>,
    pub(super) kind: ActiveKind,
    pub(super) planet_sel: usize,
    pub(super) custom: bool,
    pub(super) focused_id: i32,
    pub(super) last_hint: String,
    pub(super) last_busy: bool,
    pub(super) last_ask_keep: bool,
    pub(super) last_models_seq: u64,
    pub(super) models_loading: bool,
    pub(super) models: Vec<String>,
    pub(super) model_hint: String,
    // Act 1
    pub(super) note_breed_idx: usize,
    pub(super) note_age_tenths: u16,
    pub(super) note_breed_label: String,
    pub(super) note_syncing_age: bool,
    pub(super) note_breed_btn: HWND,
    pub(super) note_age_edit: HWND,
    pub(super) note_shuffle_btn: HWND,
    pub(super) note_confirm_btn: HWND,
    // Act 3
    pub(super) name_edit: HWND,
    pub(super) name_ok: HWND,
    pub(super) name_skip: HWND,
    // Act 4
    pub(super) planet_seg: HWND,
    pub(super) console_btn: HWND,
    pub(super) key_edit: HWND,
    pub(super) url_edit: HWND,
    pub(super) model_edit: HWND,
    pub(super) model_pick_btn: HWND,
    pub(super) model_fetch_btn: HWND,
    pub(super) call_btn: HWND,
    pub(super) keep_btn: HWND,
    pub(super) skip_btn: HWND,
}

thread_local! {
    pub(super) static WINDOW: RefCell<Option<OnboardWindow>> = const { RefCell::new(None) };
    pub(super) static ACTIONS: RefCell<Vec<OnboardUiAction>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn with_window<R>(f: impl FnOnce(&OnboardWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
        .ok()
        .flatten()
}

pub(super) fn with_window_mut<R>(f: impl FnOnce(&mut OnboardWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
        .ok()
        .flatten()
}

/// 判断给定窗口是否属于开箱输入窗（含子控件），用于前景监控过滤。
pub fn is_onboard_window(hwnd: HWND) -> bool {
    let raw = ONBOARD_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 供主消息泵转发回车、Esc 与 Tab 对话框导航（同时保留中文输入法选字回车）。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = ONBOARD_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: 先确认句柄仍然有效再转发对话框消息。
    unsafe { IsWindow(Some(hwnd)).as_bool() && IsDialogMessageW(hwnd, msg).as_bool() }
}

/// 取走用户在开箱输入窗里产生的所有动作。
pub fn drain_actions() -> Vec<OnboardUiAction> {
    ACTIONS
        .try_with(|q| {
            q.try_borrow_mut()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default()
        })
        .unwrap_or_default()
}
