//! 桌面内联快捷聊天栏：80% 半透明高斯模糊真圆角现代浮窗，与「呼叫喵星」质感统一。
//! 支持中文输入法、深浅主题热切、Per-Monitor DPI 与失焦自动收起。

mod view;

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Point;
use whisker_render::{
    frame::Frame,
    ui::{
        InputSpec, colorref,
        controls::{ButtonKind, CALL_INPUT_DARK, CALL_INPUT_LIGHT},
    },
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, CreateSolidBrush, DeleteObject, HBRUSH, HGDIOBJ, InvalidateRect,
    SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, ReleaseCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DestroyWindow, ES_AUTOHSCROLL,
    GA_ROOTOWNER, GetAncestor, GetForegroundWindow, IDOK, IsDialogMessageW, IsWindow, MSG, SW_HIDE,
    SW_SHOWNORMAL, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_io, to_wide,
    ui::{
        ChildSpec, UiFonts, apply_fonts_to_tree, apply_window_chrome, clamp_to_work, dpi_for_point,
        init_common_controls, invalidate_logical, outer_size_for_client, scale_dpi, set_cue_banner,
        spawn_child, theme,
        widgets::{self, WidgetKind},
        work_area_for_point,
    },
};

const CLASS_NAME: PCWSTR = w!("VooCatQuickChatWindow");
/// 无边框 80% 磨砂浮窗：去原生标题栏与厚边框，真圆角由 `SetWindowRgn` + 磨砂描边共同完成。
pub(super) const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0);
/// 故意不带 `WS_EX_NOACTIVATE`，保证键盘焦点与中文输入法选字正常；句柄经 `focus::is_own_window` 排除。
pub(super) const WIN_EX_STYLE: WINDOW_EX_STYLE =
    WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0);

pub(super) const ID_CHAT_EDIT: i32 = 3101;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const MAX_INPUT_CHARS: usize = 500;

/// 与「呼叫喵星」统一的 14px 窗口逻辑圆角与 10px 输入框逻辑圆角。
pub(super) const CLIENT_W: i32 = 356;
pub(super) const CLIENT_H: i32 = 80;
pub(super) const CHAT_CORNER_RADIUS: i32 = 14;
pub(super) const CHAT_INPUT_RADIUS: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect2(
    pub(super) i32,
    pub(super) i32,
    pub(super) i32,
    pub(super) i32,
);

impl Rect2 {
    /// 原生 `EDIT` 严格内缩于 10px 圆角输入框直边内区（左右各留 14px、上下各留 7px），杜绝矩形边角外露。
    pub(super) const fn edit_inner(self) -> Self {
        Self(self.0 + 14, self.1 + 7, self.2 - 28, self.3 - 14)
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

pub(super) const CHAT_INPUT: Rect2 = Rect2(14, 14, 256, 34);
pub(super) const SEND_BTN: Rect2 = Rect2(278, 16, 64, 30);
pub(super) const HINT_RECT: Rect2 = Rect2(16, 54, 324, 18);

/// 与 `render_frosted_call_bg` 圆角输入框内部填充 100% 字节级一致的实色 GDI 画刷。
pub(super) struct ChatInputBrush(pub(super) HBRUSH);

impl ChatInputBrush {
    pub(super) fn current_rgba() -> [u8; 4] {
        if theme::is_dark() {
            CALL_INPUT_DARK
        } else {
            CALL_INPUT_LIGHT
        }
    }

    pub(super) fn new() -> Self {
        // SAFETY: 创建独占实色画刷，由 `Drop` 释放。
        Self(unsafe { CreateSolidBrush(COLORREF(colorref(Self::current_rgba()))) })
    }
}

impl Drop for ChatInputBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归 `ChatInputBrush` 独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// 按当前 DPI 为快捷聊天栏应用真圆角裁剪区域（与「呼叫喵星」同款 14px 逻辑圆角）。
pub(super) unsafe fn apply_chat_round_region(hwnd: HWND, ow: i32, oh: i32, dpi: i32) {
    let r = scale_dpi(CHAT_CORNER_RADIUS, dpi).max(4);
    // SAFETY: `CreateRoundRectRgn` 创建的 HRGN 在 `SetWindowRgn` 成功后由系统接管。
    unsafe {
        let rgn = CreateRoundRectRgn(
            0,
            0,
            ow.saturating_add(1),
            oh.saturating_add(1),
            r * 2,
            r * 2,
        );
        if !rgn.is_invalid() && SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
}

pub(super) static CHAT_HWND: AtomicIsize = AtomicIsize::new(0);

pub(super) struct ChatWindow {
    pub(super) hwnd: HWND,
    pub(super) dpi: i32,
    pub(super) fonts: UiFonts,
    pub(super) input_brush: ChatInputBrush,
    pub(super) backdrop: Option<Frame>,
    pub(super) last_frame: Option<Frame>,
    pub(super) capturing_backdrop: bool,
    previous_fg: HWND,
    pub(super) edit: HWND,
    pub(super) send_btn: HWND,
    pub(super) focused: bool,
    pub(super) busy: bool,
    pub(super) last_hint: String,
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

/// 系统主题或 UI 字体切换时热更新当前打开的快捷聊天栏并重截背后毛玻璃背板。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let Some((hwnd, dpi, swap)) = with_window_mut(|w| {
        if w.hwnd.is_invalid() {
            return None;
        }
        w.input_brush = ChatInputBrush::new();
        w.backdrop = None;
        w.last_frame = None;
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
        apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        view::refresh_chat_backdrop(hwnd);
        theme::redraw_window_tree(hwnd);
    }
}

/// 在宠物头顶附近打开或前置聚焦 80% 磨砂真圆角快捷聊天栏。
pub fn open(anchor: Point, hint: &str) -> io::Result<()> {
    let existing = with_window_mut(|w| {
        // SAFETY: 仅查询句柄是否仍有效。
        if !w.hwnd.is_invalid() && unsafe { IsWindow(Some(w.hwnd)).as_bool() } {
            w.backdrop = None;
            w.last_frame = None;
            w.capturing_backdrop = true;
            Some((w.hwnd, w.edit, w.dpi))
        } else {
            None
        }
    })
    .flatten();
    if let Some((hwnd, edit, dpi)) = existing {
        let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
        let (x, y) = place_near_anchor(anchor, ow, oh, dpi);
        // SAFETY: 先隐藏再挪位并截取背后桌面，防止抓到自身旧画面，期间屏蔽失焦自动收起。
        let fresh = unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            apply_chat_round_region(hwnd, ow, oh, dpi);
            theme::capture_blurred_backdrop(hwnd, dpi)
        };
        let _ = with_window_mut(|w| {
            w.backdrop = fresh;
            w.last_frame = None;
            w.capturing_backdrop = false;
        });
        // SAFETY: 窗口句柄有效且无 RefCell 借用跨越 Win32 调用。
        unsafe {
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

/// 更新快捷聊天栏的发送按钮状态与底部画布提示文案。
pub fn update(busy: bool, hint: &str) {
    let delta = with_window_mut(|w| {
        let hint_dirty = if w.last_hint != hint {
            w.last_hint.clear();
            w.last_hint.push_str(hint);
            Some((w.hwnd, w.dpi))
        } else {
            None
        };
        let btn_h = if w.busy != busy {
            w.busy = busy;
            Some(w.send_btn)
        } else {
            None
        };
        (hint_dirty, btn_h)
    });
    if let Some((hint_dirty, btn_h)) = delta {
        if let Some((hwnd, dpi)) = hint_dirty {
            // SAFETY: 局部失效底部画布提示区域，由 `WM_PAINT` 直接重绘于 80% 磨砂背板。
            unsafe {
                invalidate_logical(
                    hwnd,
                    dpi,
                    HINT_RECT.0,
                    HINT_RECT.1,
                    HINT_RECT.2,
                    HINT_RECT.3,
                );
            }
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

/// 紧贴猫头上方（宠物逻辑画布 192×288 的气泡区下沿附近）落位，上方空间不足时放到猫下方。
fn place_near_anchor(anchor: Point, ow: i32, oh: i32, dpi: i32) -> (i32, i32) {
    let work = work_area_for_point(anchor.x, anchor.y);
    let pet_w = scale_dpi(192, dpi);
    let pet_h = scale_dpi(288, dpi);
    let cat_top = scale_dpi(96, dpi);
    let gap = scale_dpi(8, dpi);
    let raw_x = anchor.x.saturating_add((pet_w - ow) / 2);
    let above_head = anchor
        .y
        .saturating_add(cat_top)
        .saturating_sub(oh)
        .saturating_sub(gap);
    let raw_y = if above_head >= work.top + scale_dpi(8, dpi) {
        above_head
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
        apply_chat_round_region(hwnd, ow, oh, dpi);
        let backdrop = theme::capture_blurred_backdrop(hwnd, dpi);
        let (fonts, input_brush) = (UiFonts::new(dpi), ChatInputBrush::new());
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
        set_cue_banner(edit, "跟猫说点什么…");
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
            WidgetKind::FrostedPush {
                kind: ButtonKind::Primary,
            },
            false,
        );
        theme::apply_tree_control_themes(hwnd);
        Ok(ChatWindow {
            hwnd,
            dpi,
            fonts,
            input_brush,
            backdrop,
            last_frame: None,
            capturing_backdrop: false,
            previous_fg,
            edit,
            send_btn,
            focused: false,
            busy: false,
            last_hint: hint.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Rect2, b: Rect2) -> bool {
        a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
    }

    #[test]
    fn chat_layout_fits_and_clears_rounded_input_corners() {
        assert!(!overlaps(CHAT_INPUT, SEND_BTN));
        assert!(!overlaps(CHAT_INPUT, HINT_RECT));
        assert!(!overlaps(SEND_BTN, HINT_RECT));
        const {
            assert!(SEND_BTN.0 + SEND_BTN.2 <= CLIENT_W - 14);
            assert!(HINT_RECT.1 + HINT_RECT.3 <= CLIENT_H - 6);
        }
        let inner = CHAT_INPUT.edit_inner();
        assert!(inner.0 - CHAT_INPUT.0 >= 12);
        assert!((CHAT_INPUT.0 + CHAT_INPUT.2) - (inner.0 + inner.2) >= 12);
        assert!(inner.1 - CHAT_INPUT.1 >= 6);
        assert!((CHAT_INPUT.1 + CHAT_INPUT.3) - (inner.1 + inner.3) >= 6);
        assert!(inner.2 >= 180 && inner.3 >= 18);
    }
}
