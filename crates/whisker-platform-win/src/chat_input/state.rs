//! 桌面内联快捷聊天栏的线程局部状态、句柄归属判断与提交队列管理。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_platform::chat_history::ChatHistory;
use whisker_render::frame::Frame;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GetAncestor, IsDialogMessageW, IsWindow, MSG,
};

use crate::ui::UiFonts;

use super::layout::ChatInputBrush;

pub(super) static CHAT_HWND: AtomicIsize = AtomicIsize::new(0);

pub(super) struct ChatWindow {
    pub(super) hwnd: HWND,
    pub(super) dpi: i32,
    pub(super) fonts: UiFonts,
    pub(super) input_brush: ChatInputBrush,
    pub(super) acrylic: bool,
    pub(super) backdrop: Option<Frame>,
    pub(super) last_frame: Option<Frame>,
    pub(super) capturing_backdrop: bool,
    pub(super) previous_fg: HWND,
    pub(super) edit: HWND,
    pub(super) send_btn: HWND,
    pub(super) focused: bool,
    pub(super) busy: bool,
    pub(super) last_hint: String,
}

thread_local! {
    pub(super) static WINDOW: RefCell<Option<ChatWindow>> = const { RefCell::new(None) };
    pub(super) static SUBMISSIONS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    pub(super) static HISTORY: RefCell<ChatHistory> = RefCell::new(ChatHistory::default());
}

pub(super) fn record_history(text: &str) {
    let _ = HISTORY.try_with(|h| {
        if let Ok(mut g) = h.try_borrow_mut() {
            g.push(text);
        }
    });
}

pub(super) fn reset_history_cursor() {
    let _ = HISTORY.try_with(|h| {
        if let Ok(mut g) = h.try_borrow_mut() {
            g.reset_cursor();
        }
    });
}

pub(super) fn step_history(up: bool, current: &str) -> Option<String> {
    HISTORY
        .try_with(|h| {
            h.try_borrow_mut().ok().and_then(|mut g| {
                if up {
                    g.step_older(current)
                } else {
                    g.step_newer()
                }
            })
        })
        .ok()
        .flatten()
}

pub(super) fn with_window<R>(f: impl FnOnce(&ChatWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
        .ok()
        .flatten()
}

pub(super) fn with_window_mut<R>(f: impl FnOnce(&mut ChatWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
        .ok()
        .flatten()
}

/// 判断给定窗口是否属于快捷聊天栏（含子控件），用于前景监控过滤。
pub fn is_chat_window(hwnd: HWND) -> bool {
    let raw = CHAT_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 供主消息泵转发 Enter、Esc 与 Tab 对话框导航（同时保留中文输入法选字回车）。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = CHAT_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: 先确认句柄有效再转发对话框消息。
    unsafe { IsWindow(Some(hwnd)).as_bool() && IsDialogMessageW(hwnd, msg).as_bool() }
}

/// 取走用户在快捷聊天栏里提交的所有消息。
pub fn drain_submissions() -> Vec<String> {
    SUBMISSIONS
        .try_with(|q| {
            q.try_borrow_mut()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default()
        })
        .unwrap_or_default()
}
