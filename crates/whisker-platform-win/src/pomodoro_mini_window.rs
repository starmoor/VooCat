//! 番茄钟独立迷你计时浮窗（Batch 73 · 方案 B）：复用 `ui::floating_shell` 无边框圆角毛玻璃壳，支持顶部拖拽、Per-Monitor DPI、深浅主题热切与暂停/跳过/停止三钮操作。
//! 子模块导航：绘制字体与按钮布局 `paint`；快照格式化单元测试 `tests`。

mod paint;
#[cfg(test)]
mod tests;

use std::{
    collections::VecDeque,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, HBRUSH, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetMessageW, MSG, PostMessageW, PostQuitMessage, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_SETTINGCHANGE,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        UiFonts, WM_MOUSELEAVE_MSG, apply_fonts_to_tree, center_in_work, cursor_dpi_and_work,
        floating_shell::{
            SHELL_EX_STYLE, SHELL_STYLE, apply_shell_chrome, clear_close_hover, handle_nchittest,
            is_close_click, track_close_hover,
        },
        init_common_controls, outer_size_for_client, theme, widgets,
    },
};

use paint::{
    create_buttons, create_timer_font, layout_buttons, paint_mini_window, sync_toggle_label,
};

const WINDOW_CLASS: &str = "VooCatPomodoroMiniWindow";
const CLIENT_W: i32 = 210;
const CLIENT_H: i32 = 104;
const WM_APP_REFRESH: u32 = WM_APP + 41;
const ID_BTN_TOGGLE: i32 = 3101;
const ID_BTN_SKIP: i32 = 3102;
const ID_BTN_STOP: i32 = 3103;

/// 迷你计时浮窗展示的番茄钟阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MiniPomodoroPhase {
    #[default]
    Idle,
    Focus,
    Break,
}

/// 推送给迷你计时浮窗的只读状态快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MiniPomodoroSnapshot {
    pub phase: MiniPomodoroPhase,
    pub remaining_secs: u32,
    pub progress_permille: u16,
    pub paused: bool,
}

impl MiniPomodoroSnapshot {
    pub const fn phase_label(self) -> &'static str {
        match self.phase {
            MiniPomodoroPhase::Idle => "番茄钟空闲",
            MiniPomodoroPhase::Focus | MiniPomodoroPhase::Break if self.paused => "已暂停",
            MiniPomodoroPhase::Focus => "专注中",
            MiniPomodoroPhase::Break => "休息中",
        }
    }

    pub const fn pause_button_label(self) -> &'static str {
        match self.phase {
            MiniPomodoroPhase::Idle => "开始",
            _ if self.paused => "继续",
            _ => "暂停",
        }
    }

    pub fn format_mm_ss(self) -> String {
        let clamped = self.remaining_secs.min(99 * 60 + 59);
        format!("{:02}:{:02}", clamped / 60, clamped % 60)
    }
}

/// 迷你计时浮窗回传给运行时的控制动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiniPomodoroAction {
    TogglePause,
    Skip,
    Stop,
    Closed,
}

static IS_OPEN: AtomicBool = AtomicBool::new(false);
static WINDOW_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Default)]
struct MiniShared {
    snapshot: MiniPomodoroSnapshot,
    actions: VecDeque<MiniPomodoroAction>,
}

fn shared() -> &'static Mutex<MiniShared> {
    static SHARED: OnceLock<Mutex<MiniShared>> = OnceLock::new();
    SHARED.get_or_init(|| Mutex::new(MiniShared::default()))
}

fn lock_shared() -> std::sync::MutexGuard<'static, MiniShared> {
    shared().lock().unwrap_or_else(|e| e.into_inner())
}

fn push_action(action: MiniPomodoroAction) {
    lock_shared().actions.push_back(action);
}

/// 迷你浮窗当前是否处于打开状态。
pub fn is_open() -> bool {
    IS_OPEN.load(Ordering::Acquire)
}

/// 取走自上次轮询以来迷你浮窗触发的全部按钮/关闭动作。
pub fn drain_actions() -> Vec<MiniPomodoroAction> {
    lock_shared().actions.drain(..).collect()
}

/// 推送最新番茄钟状态；若浮窗尚未打开则在独立 UI 线程启动它。
pub fn open_or_update(snapshot: MiniPomodoroSnapshot) {
    lock_shared().snapshot = snapshot;
    if is_open() {
        let raw = WINDOW_HWND.load(Ordering::Acquire);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    if IS_OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("voocat-pomodoro-mini".into())
        .spawn(|| {
            run_window_loop();
            WINDOW_HWND.store(0, Ordering::Release);
            IS_OPEN.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        IS_OPEN.store(false, Ordering::Release);
    }
}

/// 关闭独立迷你计时浮窗（未打开时为空操作）。
pub fn close() {
    let raw = WINDOW_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

struct MiniWindowState {
    dpi: i32,
    fonts: UiFonts,
    timer_font: HFONT,
    acrylic: bool,
    close_hovered: bool,
}

impl Drop for MiniWindowState {
    fn drop(&mut self) {
        if !self.timer_font.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.timer_font.0));
            }
        }
    }
}

thread_local! {
    static STATE: std::cell::RefCell<Option<MiniWindowState>> = const { std::cell::RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut MiniWindowState) -> R) -> Option<R> {
    STATE
        .try_with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
        .ok()
        .flatten()
}

fn run_window_loop() {
    init_common_controls();
    let (class, title) = (to_wide(WINDOW_CLASS), to_wide("番茄钟"));
    let (dpi, work) = cursor_dpi_and_work();
    let (w, h) = outer_size_for_client(CLIENT_W, CLIENT_H, SHELL_STYLE, SHELL_EX_STYLE, dpi);
    let (x, y) = center_in_work(w, h, work);
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else {
            return;
        };
        let hi = HINSTANCE(inst.0);
        if crate::register_window_class(
            PCWSTR(class.as_ptr()),
            hi,
            CS_HREDRAW | CS_VREDRAW,
            Some(wnd_proc),
            HBRUSH::default(),
        )
        .is_err()
        {
            return;
        }
        STATE.with(|s| {
            *s.borrow_mut() = Some(MiniWindowState {
                dpi,
                fonts: UiFonts::new(dpi),
                timer_font: create_timer_font(dpi),
                acrylic: false,
                close_hovered: false,
            });
        });
        let Ok(hwnd) = CreateWindowExW(
            SHELL_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            SHELL_STYLE,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hi),
            None,
        ) else {
            STATE.with(|s| *s.borrow_mut() = None);
            return;
        };
        WINDOW_HWND.store(hwnd.0 as isize, Ordering::Release);
        let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
        with_state(|s| s.acrylic = acrylic);
        let snap = lock_shared().snapshot;
        create_buttons(hwnd, hi, dpi, snap);
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STATE.with(|s| *s.borrow_mut() = None);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => {
            let dpi = with_state(|s| s.dpi).unwrap_or(96);
            LRESULT(unsafe { handle_nchittest(hwnd, CLIENT_W, dpi, lparam) })
        }
        WM_MOUSEMOVE => {
            if let Some((dpi, mut hovered)) = with_state(|s| (s.dpi, s.close_hovered))
                && unsafe { track_close_hover(hwnd, CLIENT_W, dpi, lparam, &mut hovered) }
            {
                with_state(|s| s.close_hovered = hovered);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            if let Some((dpi, mut hovered)) = with_state(|s| (s.dpi, s.close_hovered)) {
                unsafe { clear_close_hover(hwnd, CLIENT_W, dpi, &mut hovered) };
                with_state(|s| s.close_hovered = hovered);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let dpi = with_state(|s| s.dpi).unwrap_or(96);
            if is_close_click(CLIENT_W, dpi, lparam) {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_APP_REFRESH => {
            let snap = lock_shared().snapshot;
            unsafe {
                sync_toggle_label(hwnd, snap);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let snap = lock_shared().snapshot;
            if let Some((dpi, acrylic, hovered, caption_f, timer_f)) = with_state(|s| {
                (
                    s.dpi,
                    s.acrylic,
                    s.close_hovered,
                    s.fonts.caption,
                    s.timer_font,
                )
            }) {
                unsafe {
                    paint_mini_window(hwnd, snap, dpi, acrylic, hovered, caption_f, timer_f);
                }
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = unsafe { BeginPaint(hwnd, &mut ps) };
                let _ = unsafe { EndPaint(hwnd, &ps) };
            }
            LRESULT(0)
        }
        WM_DRAWITEM if lparam.0 != 0 => {
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let (dpi, acrylic) = with_state(|s| (s.dpi, s.acrylic)).unwrap_or((96, false));
            let ok = if acrylic {
                unsafe { widgets::draw_owner_item_acrylic(dis, dpi, hwnd) }
            } else {
                unsafe { widgets::draw_owner_item(dis, dpi) }
            };
            if ok {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            let new_dpi = ((wparam.0 & 0xFFFF) as i32).max(96);
            let s_rc = unsafe { &*(lparam.0 as *const RECT) };
            let swap = with_state(|s| {
                s.dpi = new_dpi;
                let (old_h, next) = (s.fonts.handles(), UiFonts::new(new_dpi));
                let new_h = next.handles();
                let old_tf =
                    std::mem::replace(&mut s.timer_font, unsafe { create_timer_font(new_dpi) });
                (std::mem::replace(&mut s.fonts, next), old_h, new_h, old_tf)
            });
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    s_rc.left,
                    s_rc.top,
                    s_rc.right - s_rc.left,
                    s_rc.bottom - s_rc.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if let Some((old_fonts, old_h, new_h, old_tf)) = swap {
                    apply_fonts_to_tree(hwnd, old_h, new_h, new_dpi);
                    if !old_tf.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(old_tf.0));
                    }
                    drop(old_fonts);
                }
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, new_dpi);
                with_state(|s| s.acrylic = acrylic);
                layout_buttons(hwnd, new_dpi);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            let dpi = with_state(|s| s.dpi).unwrap_or(96);
            unsafe {
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
                with_state(|s| s.acrylic = acrylic);
                theme::apply_tree_control_themes(hwnd);
                theme::redraw_window_tree(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if ((wparam.0 >> 16) & 0xFFFF) as u32 == BN_CLICKED {
                match (wparam.0 & 0xFFFF) as i32 {
                    ID_BTN_TOGGLE => push_action(MiniPomodoroAction::TogglePause),
                    ID_BTN_SKIP => push_action(MiniPomodoroAction::Skip),
                    ID_BTN_STOP => push_action(MiniPomodoroAction::Stop),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            push_action(MiniPomodoroAction::Closed);
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
