//! 弹出菜单活跃状态、窗口句柄登记、主题重绘唤醒与帧提交辅助。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_render::{
    frame::Frame,
    ui::menu::{MenuItem, MenuLayout, MenuRender, MenuStyle, render_menu},
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_NULL};

use super::{present_layered, theme, with_ui_font};

pub(super) static MENU_HWND: AtomicIsize = AtomicIsize::new(0);

/// 判断给定窗口是否为当前活跃的弹出菜单，用于前景应用监控过滤。
pub(crate) fn is_menu_window(hwnd: HWND) -> bool {
    let raw = MENU_HWND.load(Ordering::Relaxed);
    raw != 0 && !hwnd.is_invalid() && hwnd.0 as isize == raw
}

/// 主题或外观变更时标记当前打开的弹出菜单重绘，并投递 `WM_NULL` 唤醒 `GetMessageW`。
pub(crate) fn refresh_appearance() {
    let hwnd = with_menu(|m| {
        m.backdrop = None;
        m.needs_redraw = true;
        m.hwnd
    });
    if let Some(hwnd) = hwnd.filter(|h| !h.is_invalid()) {
        // SAFETY: `hwnd` 为当前活跃弹出菜单句柄，投递 `WM_NULL` 仅用于唤醒消息循环。
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

pub(super) struct OwnedItem {
    pub(super) label: String,
    pub(super) checked: bool,
    pub(super) separator: bool,
    pub(super) enabled: bool,
}

pub(super) struct MenuState {
    pub(super) hwnd: HWND,
    pub(super) mem_dc: HDC,
    pub(super) bits: *mut core::ffi::c_void,
    pub(super) items: Vec<OwnedItem>,
    pub(super) layout: MenuLayout,
    pub(super) style: MenuStyle,
    pub(super) scale: f32,
    pub(super) backdrop: Option<Frame>,
    pub(super) hovered: Option<usize>,
    pub(super) pressed: Option<usize>,
    pub(super) picked: Option<usize>,
    pub(super) done: bool,
    pub(super) armed: bool,
    pub(super) needs_redraw: bool,
}

impl MenuState {
    fn borrowed_items(&self) -> Vec<MenuItem<'_>> {
        self.items
            .iter()
            .map(|it| MenuItem {
                label: it.label.as_str(),
                checked: it.checked,
                separator: it.separator,
                enabled: it.enabled,
            })
            .collect()
    }

    pub(super) fn redraw(&mut self) {
        if !self.needs_redraw || self.hwnd.is_invalid() {
            return;
        }
        self.needs_redraw = false;
        let borrowed = self.borrowed_items();
        let cur_theme = theme::current();
        let style = self.style;
        let opts = MenuRender {
            hovered: self.hovered,
            pressed: self.pressed,
            scale: self.scale,
            theme: cur_theme,
            style,
            embolden: super::super::fonts::menu_embolden(),
            backdrop: self.backdrop.as_ref(),
        };
        let frame = with_ui_font(|font| render_menu(&borrowed, &self.layout, font, opts)).flatten();
        if let Some(frame) = frame {
            // SAFETY: mem_dc 与 bits 在 MenuGuard 存活期间有效且尺寸与 layout.pixel_size(scale) 一致。
            let _ = unsafe { present_layered(self.hwnd, self.mem_dc, self.bits, &frame, None) };
        }
    }
}

thread_local! {
    pub(super) static ACTIVE_MENU: RefCell<Option<MenuState>> = const { RefCell::new(None) };
}

pub(super) fn with_menu<R>(f: impl FnOnce(&mut MenuState) -> R) -> Option<R> {
    ACTIVE_MENU
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}
