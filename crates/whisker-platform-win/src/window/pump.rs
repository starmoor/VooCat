//! 宠物窗口的 Win32 消息过程、高精度帧定时器、消息泵与线程本地收件箱。

use std::{
    cell::{Cell, RefCell},
    io,
};

use whisker_platform::{info::SessionEvent, surface::UiEvent};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, HWND, LPARAM, LRESULT, POINT, RECT, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::to_io;

mod timer;
use timer::wait_high_res;

pub(super) const TRAY_TIP: &str = "VooCat";
const TRAY_HOVER_REFRESH_MS: u64 = 400;

thread_local! {
    static INBOX: RefCell<Vec<UiEvent>> = const { RefCell::new(Vec::new()) };
    pub(super) static QUIT: Cell<bool> = const { Cell::new(false) };
    pub(super) static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
    pub(super) static TRAY: RefCell<Option<crate::tray::TrayIcon>> = const { RefCell::new(None) };
    static LAST_TRAY_HOVER_MS: Cell<u64> = const { Cell::new(0) };
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    static LAST_DRAG_CURSOR: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

pub(crate) fn tray_icon_rect() -> Option<RECT> {
    TRAY.try_with(|slot| slot.borrow().as_ref().and_then(|t| t.rect()))
        .ok()
        .flatten()
}

pub(super) fn set_capturing(on: bool) {
    let _ = CAPTURING.try_with(|c| c.set(on));
    if !on {
        let _ = LAST_DRAG_CURSOR.try_with(|c| c.set(None));
    }
}

pub(crate) fn push(event: UiEvent) {
    // 主循环只在不派发消息时取事件，这里的借用不会撞上。真撞上了就丢事件，不让 panic 穿过 FFI。
    let _ = INBOX.try_with(|inbox| inbox.try_borrow_mut().map(|mut inbox| inbox.push(event)));
}

pub(super) unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = lparam.0 as u16 as i16 as i32;
    let y = (lparam.0 >> 16) as u16 as i16 as i32;
    let taskbar_msg = TASKBAR_CREATED_MSG.try_with(Cell::get).unwrap_or(0);
    if taskbar_msg != 0 && msg == taskbar_msg {
        let _ = TRAY.try_with(|slot| {
            if let Ok(guard) = slot.try_borrow()
                && let Some(tray) = guard.as_ref()
            {
                tray.readd(TRAY_TIP);
            }
        });
        return LRESULT(0);
    }
    match msg {
        WM_MOUSEMOVE => push(UiEvent::Cursor { x, y }),
        WM_LBUTTONDOWN => {
            // 同步挂上鼠标捕获，避免 WS_EX_NOACTIVATE 窗口在等帧结束再捕获时丢掉拖动移动事件。
            unsafe { SetCapture(hwnd) };
            set_capturing(true);
            push(UiEvent::LeftDown { x, y });
        }
        // 类带 CS_DBLCLKS，双击宠物可唤醒桌面快捷聊天栏（被门控时由 driver 回退为普通点击/拖动）。
        WM_LBUTTONDBLCLK => push(UiEvent::LeftDoubleClick { x, y }),
        WM_LBUTTONUP => {
            set_capturing(false);
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            push(UiEvent::LeftUp { x, y });
        }
        WM_RBUTTONUP => push(UiEvent::RightUp { x, y }),
        crate::tray::WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_MOUSEMOVE => {
                    let now = unsafe { GetTickCount64() };
                    let already_open = crate::cat_attributes_dialog::is_hover_open();
                    let last = LAST_TRAY_HOVER_MS.try_with(Cell::get).unwrap_or(0);
                    if !already_open || now.saturating_sub(last) >= TRAY_HOVER_REFRESH_MS {
                        let _ = LAST_TRAY_HOVER_MS.try_with(|c| c.set(now));
                        push(UiEvent::TrayHover);
                    }
                }
                WM_RBUTTONUP => {
                    crate::cat_attributes_dialog::hide_hover();
                    push(UiEvent::TrayMenu);
                }
                WM_LBUTTONDBLCLK => {
                    crate::cat_attributes_dialog::hide_hover();
                    push(UiEvent::OpenSettings);
                }
                _ => {}
            }
        }
        WM_CLOSE => push(UiEvent::Close),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                push(UiEvent::Shutdown);
            }
            return LRESULT(0);
        }
        WM_WTSSESSION_CHANGE => {
            let what = match wparam.0 as u32 {
                WTS_SESSION_LOCK => Some(SessionEvent::Lock),
                WTS_SESSION_UNLOCK => Some(SessionEvent::Unlock),
                WTS_REMOTE_CONNECT => Some(SessionEvent::RemoteConnect),
                WTS_REMOTE_DISCONNECT => Some(SessionEvent::RemoteDisconnect),
                _ => None,
            };
            if let Some(what) = what {
                push(UiEvent::Lifecycle(what));
            }
        }
        WM_POWERBROADCAST => {
            let what = match wparam.0 as u32 {
                PBT_APMSUSPEND => Some(SessionEvent::Suspend),
                // 每次唤醒都先来一条 RESUMEAUTOMATIC，是人把电脑叫醒时还会再跟一条 RESUMESUSPEND。
                // 只认前一条，一次唤醒只报一次，否则内核会连发两次 Resume。
                PBT_APMRESUMEAUTOMATIC => Some(SessionEvent::Resume),
                _ => None,
            };
            if let Some(what) = what {
                push(UiEvent::Lifecycle(what));
            }
            // 文档要求处理过这条消息就回 TRUE。允许睡眠的询问消息 Vista 起不再发，回 TRUE 不拦也不放。
            return LRESULT(1);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(UiEvent::DisplayChanged),
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => {
            push(UiEvent::DisplayChanged);
        }
        WM_SETTINGCHANGE if crate::ui::theme::is_immersive_color_change(lparam) => {
            crate::ui::theme::sync_system_theme();
        }
        WM_DESTROY => {
            crate::cat_attributes_dialog::hide_hover();
            let _ = QUIT.try_with(|q| q.set(true));
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ => {
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
    }
    LRESULT(0)
}

/// 进程级 DPI 感知。必须在建任何窗口之前调一次；已经设过时会被拒，那不算错，沿用现值。
pub fn init_dpi() -> io::Result<()> {
    match unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        Ok(()) => Ok(()),
        Err(e) if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) => Ok(()),
        Err(e) => Err(to_io(e)),
    }
}

/// 等消息或超时，把积压的消息全部派发掉。返回 false 表示窗口已销毁，主循环该退出。
pub fn pump(timeout_ms: u32) -> bool {
    // SAFETY: 仅在创建窗口的 UI 线程上泵消息。
    unsafe {
        wait_high_res(timeout_ms);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                let _ = QUIT.try_with(|q| q.set(true));
                break;
            }
            if crate::onboard_input::is_dialog_message(&mut msg)
                || crate::debug_window::is_dialog_message(&mut msg)
                || crate::chat_input::is_dialog_message(&mut msg)
                || crate::settings_dialog::is_dialog_message(&mut msg)
                || crate::pet_profile_dialog::is_dialog_message(&mut msg)
                || crate::sticky_notes_window::is_dialog_message(&mut msg)
            {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    crate::cat_attributes_dialog::poll_closed();
    !QUIT.try_with(Cell::get).unwrap_or(true)
}

/// 取走积压的窗口事件并清空收件箱。只能在主循环里、不派发消息时调。
/// 鼠标移动在钩子里只留了最新位置，这里换成真实坐标；拖动捕获期间若失焦丢掉 `WM_MOUSEMOVE`，兜底用屏幕光标合成。
pub fn drain_inbox() -> Vec<UiEvent> {
    let mut has_drag_msg = false;
    let mut events: Vec<UiEvent> = INBOX
        .with(|inbox| std::mem::take(&mut *inbox.borrow_mut()))
        .into_iter()
        .map(|event| match event {
            UiEvent::Mouse {
                kind: whisker_core::perceive::MouseKind::Move,
                ..
            } => {
                let (x, y) = crate::hooks::take_move().unwrap_or((0, 0));
                UiEvent::Mouse {
                    kind: whisker_core::perceive::MouseKind::Move,
                    x,
                    y,
                }
            }
            other => {
                if matches!(
                    other,
                    UiEvent::Cursor { .. }
                        | UiEvent::LeftDown { .. }
                        | UiEvent::LeftUp { .. }
                        | UiEvent::LeftDoubleClick { .. }
                ) {
                    has_drag_msg = true;
                }
                other
            }
        })
        .collect();
    if CAPTURING.try_with(Cell::get).unwrap_or(false) && !has_drag_msg {
        let hwnd = super::pet_hwnd();
        if !hwnd.is_invalid() {
            if crate::input::left_button_down().unwrap_or(false) {
                if let Ok(pos) = crate::input::cursor_pos() {
                    let prev = LAST_DRAG_CURSOR.try_with(Cell::get).ok().flatten();
                    if prev != Some((pos.x, pos.y)) {
                        let _ = LAST_DRAG_CURSOR.try_with(|c| c.set(Some((pos.x, pos.y))));
                        let mut pt = POINT { x: pos.x, y: pos.y };
                        // SAFETY: `hwnd` 为当前线程有效的宠物窗口句柄。
                        if unsafe { ScreenToClient(hwnd, &mut pt).as_bool() } {
                            events.push(UiEvent::Cursor { x: pt.x, y: pt.y });
                        }
                    }
                }
            } else {
                set_capturing(false);
                if let Ok(pos) = crate::input::cursor_pos() {
                    let mut pt = POINT { x: pos.x, y: pos.y };
                    if unsafe { ScreenToClient(hwnd, &mut pt).as_bool() } {
                        events.push(UiEvent::LeftUp { x: pt.x, y: pt.y });
                    }
                }
            }
        }
    }
    events
}
