//! 番茄钟独立迷你计时浮窗（Batch 73 · 方案 B）：复用 `ui::floating_shell` 无边框圆角毛玻璃壳，支持顶部拖拽、Per-Monitor DPI、深浅主题热切与暂停/跳过/停止三钮操作。

use std::{
    collections::VecDeque,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
};

use whisker_render::{
    canvas::Canvas,
    ui::{PanelSurface, UiRect, primitives::draw_rounded_fill},
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, EndPaint, FW_BOLD, GetDC, HBRUSH, HFONT,
    HGDIOBJ, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GetClientRect, GetDlgItem, GetMessageW, HMENU, MSG,
    PostMessageW, PostQuitMessage, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_SETFONT, WM_SETTINGCHANGE, WS_CHILD,
    WS_TABSTOP, WS_VISIBLE,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        CompositedLabel, UiFonts, WM_MOUSELEAVE_MSG, apply_fonts_to_tree, blit_frame,
        center_in_work, cursor_dpi_and_work,
        floating_shell::{
            SHELL_EX_STYLE, SHELL_STYLE, apply_shell_chrome, clear_close_hover, handle_nchittest,
            is_close_click, paint_shell_frame, title_rect, track_close_hover,
        },
        init_common_controls, outer_size_for_client, scale_dpi, theme, widgets,
    },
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

unsafe fn create_timer_font(dpi: i32) -> HFONT {
    let face = to_wide("Segoe UI");
    let (h, w) = (-scale_dpi(26, dpi), FW_BOLD.0 as i32);
    unsafe {
        CreateFontW(
            h,
            0,
            0,
            0,
            w,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        )
    }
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
        create_buttons(hwnd, hi, dpi);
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

fn scaled_rect(l: i32, t: i32, r: i32, b: i32, dpi: i32) -> RECT {
    RECT {
        left: scale_dpi(l, dpi),
        top: scale_dpi(t, dpi),
        right: scale_dpi(r, dpi),
        bottom: scale_dpi(b, dpi),
    }
}

unsafe fn create_buttons(hwnd: HWND, inst: HINSTANCE, dpi: i32) {
    let snap = lock_shared().snapshot;
    let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32);
    let (class, font) = (
        to_wide("BUTTON"),
        with_state(|s| s.fonts.caption).unwrap_or_default(),
    );
    for (id, label, lx) in [
        (ID_BTN_TOGGLE, snap.pause_button_label(), 12),
        (ID_BTN_SKIP, "跳过", 76),
        (ID_BTN_STOP, "停止", 140),
    ] {
        let wide = to_wide(label);
        let ctrl = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class.as_ptr()),
                PCWSTR(wide.as_ptr()),
                style,
                scale_dpi(lx, dpi),
                scale_dpi(74, dpi),
                scale_dpi(58, dpi),
                scale_dpi(22, dpi),
                Some(hwnd),
                Some(HMENU(id as *mut core::ffi::c_void)),
                Some(inst),
                None,
            )
            .unwrap_or_default()
        };
        if !ctrl.is_invalid() && !font.is_invalid() {
            unsafe {
                SendMessageW(
                    ctrl,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
        }
    }
}

unsafe fn layout_buttons(hwnd: HWND, dpi: i32) {
    for (id, lx) in [(ID_BTN_TOGGLE, 12), (ID_BTN_SKIP, 76), (ID_BTN_STOP, 140)] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = SetWindowPos(
                    ctrl,
                    None,
                    scale_dpi(lx, dpi),
                    scale_dpi(74, dpi),
                    scale_dpi(58, dpi),
                    scale_dpi(22, dpi),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

unsafe fn sync_toggle_label(hwnd: HWND, snap: MiniPomodoroSnapshot) {
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_BTN_TOGGLE) } {
        let wide = to_wide(snap.pause_button_label());
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, false);
        }
    }
}

unsafe fn paint_progress_overlay(hwnd: HWND, snap: MiniPomodoroSnapshot, dpi: i32) {
    let mut rc = RECT::default();
    if !unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        return;
    }
    let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
    let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
    let Some(mut cv) = Canvas::new_pixels(pw, ph, dpi as f32 / 96.0) else {
        return;
    };
    let t = theme::current();
    let track = if t.is_dark() {
        [255, 255, 255, 36]
    } else {
        [0, 0, 0, 26]
    };
    let accent = if snap.paused || snap.phase == MiniPomodoroPhase::Idle {
        [155, 147, 138, 220]
    } else if snap.phase == MiniPomodoroPhase::Focus {
        [217, 146, 69, 240]
    } else {
        [106, 182, 130, 240]
    };
    let (bx, by, bw, bh) = (14.0, 66.0, (CLIENT_W - 28) as f32, 3.0);
    draw_rounded_fill(&mut cv, UiRect::new(bx, by, bw, bh), 1.5, track);
    let ratio = (snap.progress_permille.min(1000) as f32) / 1000.0;
    if ratio > 0.005 {
        draw_rounded_fill(
            &mut cv,
            UiRect::new(bx, by, (bw * ratio).max(3.0), bh),
            1.5,
            accent,
        );
    }
    let frame = cv.into_frame();
    let hdc = unsafe { GetDC(Some(hwnd)) };
    if !hdc.is_invalid() {
        unsafe {
            blit_frame(hdc, 0, 0, &frame);
            ReleaseDC(Some(hwnd), hdc);
        }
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
            let time_text = snap.format_mm_ss();
            if let Some((dpi, acrylic, hovered, caption_f, timer_f)) = with_state(|s| {
                (
                    s.dpi,
                    s.acrylic,
                    s.close_hovered,
                    s.fonts.caption,
                    s.timer_font,
                )
            }) {
                let t = theme::current();
                let surface = PanelSurface {
                    bg: t.window_bg,
                    cards: &[],
                    dividers: &[],
                    inputs: &[],
                };
                let (tx, ty, tw, th) = title_rect(CLIENT_W);
                let title_rc = scaled_rect(tx, ty, tx + tw, ty + th, dpi);
                let time_rc = scaled_rect(12, 30, CLIENT_W - 12, 64, dpi);
                let labels = [
                    CompositedLabel::left(
                        title_rc,
                        caption_f,
                        t.text_secondary,
                        snap.phase_label(),
                    ),
                    CompositedLabel {
                        rect: time_rc,
                        font: timer_f,
                        color: if snap.paused {
                            t.text_secondary
                        } else {
                            t.text_primary
                        },
                        text: &time_text,
                        flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX).0,
                    },
                ];
                unsafe {
                    paint_shell_frame(hwnd, dpi, CLIENT_W, acrylic, hovered, &surface, &labels);
                    paint_progress_overlay(hwnd, snap, dpi);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_snapshot_formats_labels_and_mm_ss() {
        let focus = MiniPomodoroSnapshot {
            phase: MiniPomodoroPhase::Focus,
            remaining_secs: 24 * 60 + 5,
            progress_permille: 40,
            paused: false,
        };
        assert_eq!(focus.phase_label(), "专注中");
        assert_eq!(focus.pause_button_label(), "暂停");
        assert_eq!(focus.format_mm_ss(), "24:05");
        let paused = MiniPomodoroSnapshot {
            paused: true,
            remaining_secs: 99 * 60 + 99,
            ..focus
        };
        assert_eq!(paused.phase_label(), "已暂停");
        assert_eq!(paused.pause_button_label(), "继续");
        assert_eq!(paused.format_mm_ss(), "99:59");
    }
}
