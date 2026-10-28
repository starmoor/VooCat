//! 桌面内联快捷聊天栏：原生 Win32 可聚焦紧凑浮窗，复用 Sequoia 视觉原语、Per-Monitor DPI 与中文输入法支持。

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_render::{
    frame::Frame,
    ui::{CardSpec, InputSpec, PanelSurface, controls::ButtonKind},
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, HDC, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, ReleaseCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, GA_ROOTOWNER, GetAncestor,
    GetForegroundWindow, IDCANCEL, IDOK, IsDialogMessageW, IsWindow, MSG, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_NCDESTROY, WM_PAINT, WM_SETTINGCHANGE, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_io, to_wide,
    ui::{
        ChildSpec, DM_GETDEFID, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree,
        apply_window_chrome, clamp_to_work, ctlcolor_edit, ctlcolor_static, def_id_result,
        dpi_for_point, init_common_controls, invalidate_logical, move_child, outer_size_for_client,
        paint_panel_bg_with_backdrop, scale_dpi, set_child_font, set_cue_banner, spawn_child,
        theme,
        widgets::{self, WidgetKind},
        work_area_for_point,
    },
};

const CLASS_NAME: PCWSTR = w!("VooCatQuickChatWindow");
const WIN_STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
/// 故意不带 `WS_EX_NOACTIVATE`，保证键盘焦点与中文输入法选字正常；句柄经 `focus::is_own_window` 排除。
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0);

const ID_CHAT_EDIT: i32 = 3101;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const MAX_INPUT_CHARS: usize = 500;

const CLIENT_W: i32 = 364;
const CLIENT_H: i32 = 94;

#[derive(Clone, Copy)]
struct Rect2(i32, i32, i32, i32);

impl Rect2 {
    const fn edit_inner(self) -> Self {
        Self(self.0 + 7, self.1 + 5, self.2 - 14, self.3 - 10)
    }
    const fn to_input(self, focused: bool) -> InputSpec {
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

const CHAT_INPUT: Rect2 = Rect2(22, 24, 246, 28);
const SEND_BTN: Rect2 = Rect2(276, 24, 66, 28);
const HINT_RECT: Rect2 = Rect2(16, 70, 332, 18);

static CHAT_HWND: AtomicIsize = AtomicIsize::new(0);

struct ChatWindow {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    backdrop: Option<Frame>,
    previous_fg: HWND,
    edit: HWND,
    send_btn: HWND,
    hint_label: HWND,
    focused: bool,
    busy: bool,
    last_hint: String,
}

thread_local! {
    static WINDOW: RefCell<Option<ChatWindow>> = const { RefCell::new(None) };
    static SUBMISSIONS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn with_window<R>(f: impl FnOnce(&ChatWindow) -> R) -> Option<R> {
    WINDOW
        .try_with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
        .ok()
        .flatten()
}

fn with_window_mut<R>(f: impl FnOnce(&mut ChatWindow) -> R) -> Option<R> {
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
    let existing = with_window(|w| {
        // SAFETY: 仅查询句柄是否仍有效。
        (!w.hwnd.is_invalid() && unsafe { IsWindow(Some(w.hwnd)).as_bool() })
            .then_some((w.hwnd, w.edit, w.dpi))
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
        if !win.hwnd.is_invalid() {
            // SAFETY: 句柄由本线程创建并独占持有，且已从 thread_local 移出。
            unsafe {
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
        if !prev_fg.is_invalid() && unsafe { IsWindow(Some(prev_fg)).as_bool() } {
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
            Some(wnd_proc),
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

unsafe fn paint_window(hwnd: HWND) {
    let _ = with_window(|w| {
        let cards = [CardSpec::new(12.0, 10.0, 340.0, 56.0)];
        let inputs = [CHAT_INPUT.to_input(w.focused)];
        let surface = PanelSurface {
            bg: theme::current().window_bg,
            cards: &cards,
            dividers: &[],
            inputs: &inputs,
        };
        unsafe { paint_panel_bg_with_backdrop(hwnd, w.dpi, &surface, w.backdrop.as_ref()) };
    });
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let Some((edit, send_btn, hint_label)) = with_window(|w| (w.edit, w.send_btn, w.hint_label))
    else {
        return;
    };
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    unsafe {
        for (h, r, f) in [
            (edit, CHAT_INPUT.edit_inner(), next_fonts.body),
            (send_btn, SEND_BTN, next_fonts.semibold),
            (hint_label, HINT_RECT, next_fonts.caption),
        ] {
            set_child_font(h, f);
            move_child(h, new_dpi, r.0, r.1, r.2, r.3);
        }
    }
    let old_fonts = with_window_mut(|w| {
        w.dpi = new_dpi;
        std::mem::replace(&mut w.fonts, next_fonts)
    });
    drop(old_fonts);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn update_focus_ring(hwnd: HWND, gained: bool) {
    let changed = with_window_mut(|w| {
        let prev = w.focused;
        w.focused = gained;
        (prev != gained).then_some(w.dpi)
    })
    .flatten();
    if let Some(dpi) = changed {
        unsafe {
            invalidate_logical(
                hwnd,
                dpi,
                CHAT_INPUT.0 - 4,
                CHAT_INPUT.1 - 4,
                CHAT_INPUT.2 + 8,
                CHAT_INPUT.3 + 8,
            );
        }
    }
}

fn handle_command(hwnd: HWND, id: i32, code: u32) {
    if id == ID_CHAT_EDIT {
        if code == EN_SETFOCUS {
            update_focus_ring(hwnd, true);
        } else if code == EN_KILLFOCUS {
            update_focus_ring(hwnd, false);
        }
        return;
    }
    if id == IDOK.0 && code == BN_CLICKED {
        let target = with_window(|w| (!w.busy).then_some(w.edit)).flatten();
        if let Some(edit) = target {
            // SAFETY: 读取同进程输入框文本。
            let text = unsafe { crate::window_text(edit) };
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let _ = SUBMISSIONS
                    .try_with(|q| q.try_borrow_mut().map(|mut g| g.push(trimmed.to_string())));
            }
        }
    } else if id == IDCANCEL.0 && code == BN_CLICKED {
        destroy();
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint_window(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(IDOK.0),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dpi = with_window(|w| w.dpi).unwrap_or(96);
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            if unsafe { widgets::draw_owner_item(dis, dpi) } {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let t = theme::current();
            with_window(|w| unsafe {
                ctlcolor_static(hdc, t.text_secondary, t.window_bg, w.brushes.window_bg)
            })
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_window(|w| unsafe { ctlcolor_edit(hdc, ctrl, &w.brushes) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let edit = with_window(|w| {
                let hit = px >= scale_dpi(CHAT_INPUT.0, w.dpi)
                    && px < scale_dpi(CHAT_INPUT.0 + CHAT_INPUT.2, w.dpi)
                    && py >= scale_dpi(CHAT_INPUT.1, w.dpi)
                    && py < scale_dpi(CHAT_INPUT.1 + CHAT_INPUT.3, w.dpi);
                hit.then_some(w.edit)
            })
            .flatten();
            if let Some(edit) = edit {
                unsafe {
                    let _ = SetFocus(Some(edit));
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            unsafe { handle_dpi_changed(hwnd, wparam, lparam) };
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            handle_command(hwnd, id, code);
            LRESULT(0)
        }
        WM_CLOSE => {
            destroy();
            LRESULT(0)
        }
        WM_NCDESTROY => {
            CHAT_HWND.store(0, Ordering::Relaxed);
            let _ = WINDOW
                .try_with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()))
                .ok()
                .flatten();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }));
    res.unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
