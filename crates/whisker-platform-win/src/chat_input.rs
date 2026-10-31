//! 桌面内联快捷聊天栏：原生 Win32 可聚焦紧凑浮窗，复用 Sequoia 视觉原语、Per-Monitor DPI 与中文输入法支持。

mod view;

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_render::{
    frame::Frame,
    ui::{InputSpec, controls::ButtonKind},
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, ReleaseCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DestroyWindow, ES_AUTOHSCROLL,
    GA_ROOTOWNER, GetAncestor, GetForegroundWindow, IDOK, IsDialogMessageW, IsWindow, MSG,
    SW_SHOWNORMAL, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_io, to_wide,
    ui::{
        ChildSpec, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome,
        clamp_to_work, dpi_for_point, init_common_controls, outer_size_for_client, scale_dpi,
        set_cue_banner, spawn_child, theme,
        widgets::{self, WidgetKind},
        work_area_for_point,
    },
};

const CLASS_NAME: PCWSTR = w!("VooCatQuickChatWindow");
pub(super) const WIN_STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
/// 故意不带 `WS_EX_NOACTIVATE`，保证键盘焦点与中文输入法选字正常；句柄经 `focus::is_own_window` 排除。
pub(super) const WIN_EX_STYLE: WINDOW_EX_STYLE =
    WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0);

pub(super) const ID_CHAT_EDIT: i32 = 3101;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const MAX_INPUT_CHARS: usize = 500;

pub(super) const CLIENT_W: i32 = 364;
pub(super) const CLIENT_H: i32 = 94;

#[derive(Clone, Copy)]
pub(super) struct Rect2(
    pub(super) i32,
    pub(super) i32,
    pub(super) i32,
    pub(super) i32,
);

impl Rect2 {
    pub(super) const fn edit_inner(self) -> Self {
        Self(self.0 + 7, self.1 + 5, self.2 - 14, self.3 - 10)
    }
    pub(super) const fn to_input(self, focused: bool) -> InputSpec {
        InputSpec::new(
            self.0 as f32,
            self.1 as f32,
            self.2 as f32,
            self.3 as f32,
            focused,
            true,
        )
    }
}

pub(super) const CHAT_INPUT: Rect2 = Rect2(22, 24, 246, 28);
pub(super) const SEND_BTN: Rect2 = Rect2(276, 24, 66, 28);
pub(super) const HINT_RECT: Rect2 = Rect2(16, 70, 332, 18);

pub(super) static CHAT_HWND: AtomicIsize = AtomicIsize::new(0);

pub(super) struct ChatWindow {
    pub(super) hwnd: HWND,
    pub(super) dpi: i32,
    pub(super) fonts: UiFonts,
    pub(super) brushes: UiBrushes,
    pub(super) backdrop: Option<Frame>,
    previous_fg: HWND,
    pub(super) edit: HWND,
    pub(super) send_btn: HWND,
    pub(super) hint_label: HWND,
    pub(super) focused: bool,
    pub(super) busy: bool,
    last_hint: String,
}

thread_local! {
    pub(super) static WINDOW: RefCell<Option<ChatWindow>> = const { RefCell::new(None) };
    pub(super) static SUBMISSIONS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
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

/// 系统主题或 UI 字体切换时热更新当前打开的快捷聊天栏。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let Some((hwnd, dpi, swap)) = with_window_mut(|w| {
        if w.hwnd.is_invalid() {
            return None;
        }
        w.brushes = UiBrushes::new();
        w.backdrop = None;
        let swap = font_changed.then(|| {
            let old_h = w.fonts.handles();
            let next = UiFonts::new(w.dpi);
            let new_h = next.handles();
            (std::mem::replace(&mut w.fonts, next), old_h, new_h)
        });
        Some((w.hwnd, w.dpi, swap))
    })
    .flatten() else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程快捷聊天栏。
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
    }
}

/// 在宠物锚点附近打开或前置聚焦快捷聊天栏。
pub fn open(anchor: Point, hint: &str) -> io::Result<()> {
    let existing = with_window_mut(|w| {
        // SAFETY: 仅查询句柄是否仍有效。
        if !w.hwnd.is_invalid() && unsafe { IsWindow(Some(w.hwnd)).as_bool() } {
            w.backdrop = None;
            Some((w.hwnd, w.edit, w.dpi))
        } else {
            None
        }
    })
    .flatten();
    if let Some((hwnd, edit, dpi)) = existing {
        let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
        let (x, y) = place_near_anchor(anchor, ow, oh, dpi);
        // SAFETY: 窗口句柄有效且无 RefCell 借用跨越 Win32 调用。
        unsafe {
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(edit));
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        let busy = with_window(|w| w.busy).unwrap_or(false);
        update(busy, hint);
        return Ok(());
    }
    let prev = unsafe { GetForegroundWindow() };
    let own = prev.is_invalid() || is_chat_window(prev) || prev == crate::window::pet_hwnd();
    let prev_fg = if own { HWND::default() } else { prev };
    destroy();
    let win = create_window(anchor, hint, prev_fg)?;
    let (hwnd, edit) = (win.hwnd, win.edit);
    CHAT_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    WINDOW.with(|cell| *cell.borrow_mut() = Some(win));
    // SAFETY: 新建窗口与输入框句柄有效。
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(edit));
    }
    Ok(())
}

/// 更新快捷聊天栏的发送按钮状态与底部提示文案。
pub fn update(busy: bool, hint: &str) {
    let delta = with_window_mut(|w| {
        let hint_h = if w.last_hint != hint {
            w.last_hint.clear();
            w.last_hint.push_str(hint);
            Some(w.hint_label)
        } else {
            None
        };
        let btn_h = if w.busy != busy {
            w.busy = busy;
            Some(w.send_btn)
        } else {
            None
        };
        (hint_h, btn_h)
    });
    if let Some((hint_h, btn_h)) = delta {
        if let Some(label) = hint_h {
            set_text(label, hint);
        }
        if let Some(btn) = btn_h {
            // SAFETY: 按钮句柄有效且无 RefCell 借用跨越 Win32 调用。
            unsafe {
                let _ = EnableWindow(btn, !busy);
            }
        }
    }
}

/// 关闭并销毁快捷聊天栏及关联资源，并归还关闭前的前台窗口避免影响桌面拖动。
pub fn destroy() {
    let old = WINDOW
        .try_with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
        .ok()
        .flatten();
    CHAT_HWND.store(0, Ordering::Relaxed);
    if let Some(win) = old {
        let prev_fg = win.previous_fg;
        let mut had_focus = false;
        if !win.hwnd.is_invalid() {
            // SAFETY: 句柄由本线程创建并独占持有，且已从 thread_local 移出。
            unsafe {
                let fg = GetForegroundWindow();
                had_focus = !fg.is_invalid()
                    && (fg == win.hwnd || GetAncestor(fg, GA_ROOTOWNER) == win.hwnd);
                let cap = GetCapture();
                if !cap.is_invalid()
                    && (cap == win.hwnd || GetAncestor(cap, GA_ROOTOWNER) == win.hwnd)
                {
                    let _ = ReleaseCapture();
                }
                let _ = DestroyWindow(win.hwnd);
            }
        }
        drop(win);
        if had_focus && !prev_fg.is_invalid() && unsafe { IsWindow(Some(prev_fg)).as_bool() } {
            // SAFETY: 仅在销毁前本输入窗或其子控件处于前台且 `prev_fg` 有效时恢复焦点。
            let _ = unsafe { SetForegroundWindow(prev_fg) };
        }
    }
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

fn set_text(hwnd: HWND, text: &str) {
    if !hwnd.is_invalid() {
        let wide = to_wide(text);
        // SAFETY: 控件句柄有效，wide 以 0 结尾。
        unsafe {
            let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
        }
    }
}

fn place_near_anchor(anchor: Point, ow: i32, oh: i32, dpi: i32) -> (i32, i32) {
    let work = work_area_for_point(anchor.x, anchor.y);
    let pet_w = scale_dpi(192, dpi);
    let pet_h = scale_dpi(288, dpi);
    let gap = scale_dpi(10, dpi);
    let raw_x = anchor.x.saturating_add((pet_w - ow) / 2);
    let above_y = anchor.y.saturating_sub(oh).saturating_sub(gap);
    let raw_y = if above_y >= work.top + scale_dpi(8, dpi) {
        above_y
    } else {
        anchor.y.saturating_add(pet_h).saturating_add(gap)
    };
    clamp_to_work(raw_x, raw_y, ow, oh, work)
}

fn create_window(anchor: Point, hint: &str, previous_fg: HWND) -> io::Result<ChatWindow> {
    init_common_controls();
    let dpi = dpi_for_point(anchor.x, anchor.y);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = place_near_anchor(anchor, ow, oh, dpi);
    let title_w = to_wide("聊一句");
    // SAFETY: 全部 Win32 窗口与子控件均在当前 UI 线程创建。
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).map_err(to_io)?.into();
        crate::register_window_class(
            CLASS_NAME,
            hinst,
            CS_HREDRAW | CS_VREDRAW,
            Some(view::wnd_proc),
            HBRUSH::default(),
        )?;
        let hwnd = CreateWindowExW(
            WIN_EX_STYLE,
            CLASS_NAME,
            PCWSTR(title_w.as_ptr()),
            WIN_STYLE,
            x,
            y,
            ow,
            oh,
            None,
            None,
            Some(hinst),
            None,
        )
        .map_err(to_io)?;
        apply_window_chrome(hwnd);
        let backdrop = theme::capture_blurred_backdrop(hwnd, dpi);
        let (fonts, brushes) = (UiFonts::new(dpi), UiBrushes::new());
        let make = |class, text, style, r: Rect2, font, id| {
            spawn_child(
                hwnd,
                hinst,
                font,
                dpi,
                &ChildSpec {
                    class,
                    text,
                    style: WINDOW_STYLE(style),
                    x: r.0,
                    y: r.1,
                    w: r.2,
                    h: r.3,
                    id,
                },
            )
        };
        let edit = make(
            "EDIT",
            "",
            WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            CHAT_INPUT.edit_inner(),
            fonts.body,
            ID_CHAT_EDIT,
        );
        set_cue_banner(edit, "说点什么…");
        SendMessageW(
            edit,
            EM_SETLIMITTEXT,
            Some(WPARAM(MAX_INPUT_CHARS)),
            Some(LPARAM(0)),
        );
        let send_btn = make(
            "BUTTON",
            "发送",
            WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32,
            SEND_BTN,
            fonts.semibold,
            IDOK.0,
        );
        widgets::attach_widget(
            send_btn,
            WidgetKind::Push {
                kind: ButtonKind::Primary,
                bg: SurfaceRole::Card,
            },
            false,
        );
        let hint_label = make(
            "STATIC",
            hint,
            WS_CHILD.0 | WS_VISIBLE.0,
            HINT_RECT,
            fonts.caption,
            0,
        );
        theme::apply_tree_control_themes(hwnd);
        Ok(ChatWindow {
            hwnd,
            dpi,
            fonts,
            brushes,
            backdrop,
            previous_fg,
            edit,
            send_btn,
            hint_label,
            focused: false,
            busy: false,
            last_hint: hint.to_string(),
        })
    }
}
