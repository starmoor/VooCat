//! 桌面内联快捷聊天栏：80% 半透明高斯模糊真圆角现代浮窗，与「呼叫喵星」质感统一。
//! 支持中文输入法、深浅主题热切、Per-Monitor DPI 与失焦自动收起。
//! 子模块导航：几何布局与画刷 `layout`、窗口创建 `create`、状态与队列 `state`、绘制与消息过程 `view`、几何布局测试 `tests`。

mod create;
mod layout;
mod state;
mod view;

use layout::{
    CHAT_INPUT, ChatInputBrush, HINT_RECT, Rect2, SEND_BTN, apply_chat_round_region,
    place_near_anchor,
};
pub(crate) use state::is_dialog_message;
use state::{CHAT_HWND, ChatWindow, SUBMISSIONS, WINDOW, with_window, with_window_mut};
pub use state::{drain_submissions, is_chat_window};

use std::{io, sync::atomic::Ordering};

use whisker_core::geom::Point;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, ReleaseCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GA_ROOTOWNER, GetAncestor, GetForegroundWindow, IsWindow, SW_HIDE,
    SW_SHOWNORMAL, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::ui::{UiFonts, apply_fonts_to_tree, invalidate_logical, outer_size_for_client, theme};

/// 无边框 80% 磨砂浮窗：去原生标题栏与厚边框，真圆角由 `SetWindowRgn` + 磨砂描边共同完成。
pub(super) const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0);
/// 故意不带 `WS_EX_NOACTIVATE`，保证键盘焦点与中文输入法选字正常；句柄经 `focus::is_own_window` 排除。
pub(super) const WIN_EX_STYLE: WINDOW_EX_STYLE =
    WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0);

pub(super) const ID_CHAT_EDIT: i32 = 3101;

/// 与「呼叫喵星」统一的 14px 窗口逻辑圆角与 10px 输入框逻辑圆角。
pub(super) const CLIENT_W: i32 = 356;
pub(super) const CLIENT_H: i32 = 80;
pub(super) const CHAT_CORNER_RADIUS: i32 = 14;
pub(super) const CHAT_INPUT_RADIUS: f32 = 10.0;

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
        let acrylic = theme::apply_window_acrylic(hwnd);
        let _ = with_window_mut(|w| w.acrylic = acrylic);
        theme::apply_tree_control_themes(hwnd);
        if !acrylic {
            view::refresh_chat_backdrop(hwnd);
        }
        theme::redraw_window_tree(hwnd);
    }
}

/// 在宠物头顶附近打开或前置聚焦 80% 磨砂真圆角快捷聊天栏。
pub fn open(anchor: Point, hint: &str) -> io::Result<()> {
    state::reset_history_cursor();
    let existing = with_window_mut(|w| {
        // SAFETY: 仅查询句柄是否仍有效。
        if !w.hwnd.is_invalid() && unsafe { IsWindow(Some(w.hwnd)).as_bool() } {
            w.backdrop = None;
            w.last_frame = None;
            w.capturing_backdrop = !w.acrylic;
            Some((w.hwnd, w.edit, w.dpi, w.acrylic))
        } else {
            None
        }
    })
    .flatten();
    if let Some((hwnd, edit, dpi, acrylic)) = existing {
        let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
        let (x, y) = place_near_anchor(anchor, ow, oh, dpi);
        let fresh = if acrylic {
            // SAFETY: Win11 原生实时 Acrylic 无需隐藏重截，直接移动并重绘即可。
            unsafe {
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            }
            None
        } else {
            // SAFETY: 先隐藏再挪位并截取背后桌面，防止抓到自身旧画面，期间屏蔽失焦自动收起。
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                apply_chat_round_region(hwnd, ow, oh, dpi);
                theme::capture_blurred_backdrop(hwnd, dpi)
            }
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
    let win = create::create_window(anchor, hint, prev_fg)?;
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
    state::reset_history_cursor();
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

#[cfg(test)]
mod tests;
