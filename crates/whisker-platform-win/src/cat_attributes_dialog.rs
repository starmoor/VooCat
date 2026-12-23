//! 窄长型「猫咪状态」无边框毛玻璃浮卡：支持右键菜单弹出与托盘图标悬停快览，点击卡外或按 Esc 立即收起。
//! 子模块导航：托盘悬停非模态浮卡 `hover`；窄长网格常量 `layout`；毛玻璃与四段左右对齐绘制 `paint`。

mod hover;
mod layout;
mod paint;

use std::{cell::RefCell, io};

use whisker_platform::cat_attributes::CatAttributesView;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetCursorPos, GetMessageW, HTCAPTION, HTCLIENT, MSG, PostQuitMessage, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage,
    WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_NCHITTEST,
    WM_PAINT, WM_SETTINGCHANGE,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiFonts, cursor_dpi_and_work,
        floating_shell::{SHELL_EX_STYLE, SHELL_STYLE, apply_shell_chrome},
        init_common_controls, outer_size_for_client, scale_dpi, theme,
    },
};

use layout::{CLIENT_H, CLIENT_W};
use paint::paint_card;

const DIALOG_CLASS: &str = "VooCatCatAttributesCard";
const DRAG_BAND_H: i32 = 42;

struct CardState {
    hwnd: HWND,
    dpi: i32,
    fonts: UiFonts,
    acrylic: bool,
    armed: bool,
    view: CatAttributesView,
    done: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<CardState>> = const { RefCell::new(None) };
}

struct CardGuard {
    hwnd: HWND,
}

impl Drop for CardGuard {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        ACTIVE.with(|slot| *slot.borrow_mut() = None);
    }
}

fn with_active<R>(f: impl FnOnce(&mut CardState) -> R) -> Option<R> {
    ACTIVE
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}

fn place_near_cursor(w: i32, h: i32, work: RECT, dpi: i32) -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let gap = scale_dpi(14, dpi);
    let edge = scale_dpi(8, dpi);
    let mut x = pt.x + gap;
    if x + w > work.right - edge {
        x = pt.x - w - gap;
    }
    let max_x = (work.right - edge - w).max(work.left + edge);
    let mut y = pt.y - h / 2;
    let max_y = (work.bottom - edge - h).max(work.top + edge);
    x = x.clamp(work.left + edge, max_x);
    y = y.clamp(work.top + edge, max_y);
    (x, y)
}

/// 在系统托盘图标上方弹出或刷新非模态迷你状态浮卡。
pub fn show_hover(view: &CatAttributesView, anchor: Option<RECT>) {
    hover::show_or_update(view, anchor);
}

/// 关闭系统托盘悬停状态浮卡（未显示时为空操作）。
pub fn hide_hover() {
    hover::hide();
}

/// 托盘悬停状态浮卡当前是否正在显示。
pub(crate) fn is_hover_open() -> bool {
    hover::is_open()
}

/// 响应全局主题或字体切换，热刷新当前已打开的猫咪状态卡（含托盘悬停卡与菜单浮卡）。
pub(crate) fn refresh_appearance(font_changed: bool) {
    hover::refresh_appearance(font_changed);
    let info = with_active(|s| {
        let old = if font_changed {
            Some(std::mem::replace(&mut s.fonts, UiFonts::new(s.dpi)))
        } else {
            None
        };
        (s.hwnd, s.dpi, old)
    });
    if let Some((hwnd, dpi, old_fonts)) = info
        && !hwnd.is_invalid()
    {
        unsafe {
            let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
            with_active(|s| s.acrylic = acrylic);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        drop(old_fonts);
    }
}

fn finish_and_destroy() {
    let hwnd = ACTIVE
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let state = g.take()?;
            Some(state.hwnd)
        })
        .ok()
        .flatten();
    if let Some(hwnd) = hwnd
        && !hwnd.is_invalid()
    {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn open_window(view: &CatAttributesView) -> io::Result<HWND> {
    hover::hide();
    if let Some(existing) = with_active(|s| s.hwnd)
        && !existing.is_invalid()
    {
        with_active(|s| s.view = view.clone());
        unsafe {
            let _ = InvalidateRect(Some(existing), None, false);
            let _ = ShowWindow(existing, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(existing);
        }
        return Ok(existing);
    }
    init_common_controls();

    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("猫咪状态");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) =
        outer_size_for_client(CLIENT_W, CLIENT_H, SHELL_STYLE, SHELL_EX_STYLE, dpi);
    let (x, y) = place_near_cursor(width, height, work, dpi);

    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            HINSTANCE(instance.0),
            CS_HREDRAW | CS_VREDRAW,
            Some(wnd_proc),
            HBRUSH::default(),
        )?;
        ACTIVE.with(|slot| {
            *slot.borrow_mut() = Some(CardState {
                hwnd: HWND::default(),
                dpi,
                fonts: UiFonts::new(dpi),
                acrylic: false,
                armed: false,
                view: view.clone(),
                done: false,
            });
        });
        let hwnd = match CreateWindowExW(
            SHELL_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            SHELL_STYLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                finish_and_destroy();
                return Err(to_io(e));
            }
        };
        let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
        with_active(|s| {
            s.hwnd = hwnd;
            s.acrylic = acrylic;
        });
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        with_active(|s| s.armed = true);
        Ok(hwnd)
    }
}

/// 非阻塞弹出「猫咪状态」无边框毛玻璃浮卡（点击卡外或按 Esc 自动收起）。
pub fn open_modeless(view: &CatAttributesView) -> io::Result<()> {
    let _ = open_window(view)?;
    Ok(())
}

/// 主消息泵每拍调用：若浮卡已失焦或按 Esc 关闭，立即销毁窗口并释放状态。
pub(crate) fn poll_closed() {
    if with_active(|s| s.done).unwrap_or(false) {
        finish_and_destroy();
    }
}

/// 进程退出时关闭尚未收起的猫咪状态浮卡。
pub(crate) fn close() {
    hover::hide();
    if with_active(|_| ()).is_some() {
        finish_and_destroy();
    }
}

/// 兼容旧调用方的模态打开入口。
pub fn show(view: &CatAttributesView) -> io::Result<Option<String>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    let hwnd = open_window(view)?;
    let _guard = CardGuard { hwnd };
    unsafe {
        let mut msg = MSG::default();
        while !ACTIVE.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done)) {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == 0 {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if ret.0 < 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    std::mem::forget(_guard);
    finish_and_destroy();
    Ok(None)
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
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            if unsafe { ScreenToClient(hwnd, &mut pt).as_bool() }
                && pt.y >= 0
                && pt.y < scale_dpi(DRAG_BAND_H, dpi)
            {
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_KEYDOWN if (wparam.0 & 0xFFFF) as u16 == VK_ESCAPE.0 => {
            with_active(|s| s.done = true);
            LRESULT(0)
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with_active(|s| {
                if s.armed {
                    s.done = true;
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            with_active(|s| unsafe {
                paint_card(hwnd, s.dpi, s.acrylic, &s.fonts, &s.view);
            });
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            let new_dpi = ((wparam.0 & 0xFFFF) as i32).max(96);
            let s_rc = unsafe { &*(lparam.0 as *const RECT) };
            let old_fonts = with_active(|s| {
                s.dpi = new_dpi;
                std::mem::replace(&mut s.fonts, UiFonts::new(new_dpi))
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
                drop(old_fonts);
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, new_dpi);
                with_active(|s| s.acrylic = acrylic);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
            unsafe {
                let acrylic = apply_shell_chrome(hwnd, CLIENT_W, CLIENT_H, dpi);
                with_active(|s| s.acrylic = acrylic);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_active(|s| s.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
