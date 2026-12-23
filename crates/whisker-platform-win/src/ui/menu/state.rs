//! 弹出菜单活跃状态、二级子菜单窗口管理、句柄登记与帧提交辅助。

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Rect;
use whisker_render::{
    frame::Frame,
    ui::menu::{MenuItem, MenuLayout, MenuRender, MenuStyle, blur_backdrop, render_menu},
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, PostMessageW, SW_SHOWNOACTIVATE, ShowWindow, WM_NULL,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::{to_wide, window::create_dib};

use super::{MENU_CLASS, present_layered, theme, with_ui_font};

pub(super) static MENU_HWND: AtomicIsize = AtomicIsize::new(0);
pub(super) static SUBMENU_HWND: AtomicIsize = AtomicIsize::new(0);

/// 判断给定窗口是否为当前活跃的弹出菜单（含二级子菜单），用于前景应用监控过滤。
pub(crate) fn is_menu_window(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let raw = hwnd.0 as isize;
    let main = MENU_HWND.load(Ordering::Relaxed);
    let sub = SUBMENU_HWND.load(Ordering::Relaxed);
    (main != 0 && raw == main) || (sub != 0 && raw == sub)
}

/// 主题或外观变更时标记当前打开的弹出菜单与子菜单重绘，并投递 `WM_NULL` 唤醒 `GetMessageW`。
pub(crate) fn refresh_appearance() {
    let hwnd = with_menu(|m| {
        m.backdrop = None;
        m.needs_redraw = true;
        if let Some(sub) = m.active_sub.as_mut() {
            sub.backdrop = None;
            sub.needs_redraw = true;
        }
        m.hwnd
    });
    if let Some(hwnd) = hwnd.filter(|h| !h.is_invalid()) {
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
    pub(super) has_submenu: bool,
    pub(super) raw_index: Option<usize>,
}

pub(super) struct ActiveSubmenu {
    pub(super) parent_idx: usize,
    pub(super) hwnd: HWND,
    pub(super) mem_dc: HDC,
    pub(super) bitmap: HBITMAP,
    pub(super) old_bitmap: HGDIOBJ,
    pub(super) bits: *mut core::ffi::c_void,
    pub(super) win_x: i32,
    pub(super) win_y: i32,
    pub(super) layout: MenuLayout,
    pub(super) backdrop: Option<Frame>,
    pub(super) hovered: Option<usize>,
    pub(super) pressed: Option<usize>,
    pub(super) needs_redraw: bool,
}

impl Drop for ActiveSubmenu {
    fn drop(&mut self) {
        SUBMENU_HWND.store(0, Ordering::Relaxed);
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.mem_dc.is_invalid() {
                SelectObject(self.mem_dc, self.old_bitmap);
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

pub(super) struct MenuState {
    pub(super) hwnd: HWND,
    pub(super) inst: HINSTANCE,
    pub(super) mem_dc: HDC,
    pub(super) bits: *mut core::ffi::c_void,
    pub(super) win_x: i32,
    pub(super) win_y: i32,
    pub(super) work: [i32; 4],
    pub(super) items: Vec<OwnedItem>,
    pub(super) submenus: Vec<Option<Vec<OwnedItem>>>,
    pub(super) active_sub: Option<ActiveSubmenu>,
    pub(super) pending_sub: Option<Option<(usize, bool)>>,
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

fn borrow_items(items: &[OwnedItem]) -> Vec<MenuItem<'_>> {
    items
        .iter()
        .map(|it| MenuItem {
            label: it.label.as_str(),
            checked: it.checked,
            separator: it.separator,
            enabled: it.enabled,
            has_submenu: it.has_submenu,
        })
        .collect()
}

impl MenuState {
    pub(super) fn sync_submenu(&mut self) {
        let Some(cmd) = self.pending_sub.take() else {
            return;
        };
        let Some((parent_idx, focus_first)) = cmd else {
            self.active_sub = None;
            return;
        };
        if self
            .active_sub
            .as_ref()
            .is_some_and(|s| s.parent_idx == parent_idx)
        {
            if focus_first && let Some(sub) = self.active_sub.as_mut() {
                sub.hovered = sub.layout.first_enabled();
                sub.needs_redraw = true;
            }
            return;
        }
        self.active_sub = None;
        let Some(children) = self.submenus.get(parent_idx).and_then(|s| s.as_ref()) else {
            return;
        };
        let Some(parent_row) = self.layout.row_rects.get(parent_idx).copied().flatten() else {
            return;
        };
        let borrowed = borrow_items(children);
        let Some(layout) =
            with_ui_font(|font| MenuLayout::compute_with_style(&borrowed, font, self.style))
        else {
            return;
        };
        let s = self.scale;
        let parent_panel_screen = [
            self.win_x + (self.layout.panel.x * s).round() as i32,
            self.win_y + (self.layout.panel.y * s).round() as i32,
            self.win_x + (self.layout.panel.right() * s).round() as i32,
            self.win_y + (self.layout.panel.bottom() * s).round() as i32,
        ];
        let parent_row_top_screen = self.win_y + (parent_row.y * s).round() as i32;
        let (pw, ph) = layout.pixel_size(s);
        let (sub_x, sub_y) =
            layout.place_submenu(parent_panel_screen, parent_row_top_screen, self.work, s);
        let backdrop =
            crate::capture::capture_region(Rect::new(sub_x, sub_y, pw as i32, ph as i32))
                .ok()
                .map(|raw| blur_backdrop(&raw, s));
        let initial_hover = if focus_first {
            layout.first_enabled()
        } else {
            None
        };
        let cur_theme = theme::current();
        let embolden = super::super::fonts::menu_embolden();
        let Some(frame) = with_ui_font(|font| {
            let opts = MenuRender {
                hovered: initial_hover,
                pressed: None,
                scale: s,
                theme: cur_theme,
                style: self.style,
                embolden,
                backdrop: backdrop.as_ref(),
            };
            render_menu(&borrowed, &layout, font, opts)
        })
        .flatten() else {
            return;
        };

        let class = to_wide(MENU_CLASS);
        unsafe {
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                sub_x,
                sub_y,
                pw as i32,
                ph as i32,
                Some(self.hwnd),
                None,
                Some(self.inst),
                None,
            ) else {
                return;
            };
            let Ok((mem_dc, bitmap, old_bitmap, bits)) = create_dib(pw as i32, ph as i32) else {
                let _ = DestroyWindow(hwnd);
                return;
            };
            if present_layered(hwnd, mem_dc, bits, &frame, Some((sub_x, sub_y))).is_err() {
                let _ = DestroyWindow(hwnd);
                SelectObject(mem_dc, old_bitmap);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(mem_dc);
                return;
            }
            SUBMENU_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            self.active_sub = Some(ActiveSubmenu {
                parent_idx,
                hwnd,
                mem_dc,
                bitmap,
                old_bitmap,
                bits,
                win_x: sub_x,
                win_y: sub_y,
                layout,
                backdrop,
                hovered: initial_hover,
                pressed: None,
                needs_redraw: false,
            });
        }
    }

    pub(super) fn redraw(&mut self) {
        self.sync_submenu();
        let cur_theme = theme::current();
        let embolden = super::super::fonts::menu_embolden();
        if self.needs_redraw && !self.hwnd.is_invalid() {
            self.needs_redraw = false;
            let borrowed = borrow_items(&self.items);
            let opts = MenuRender {
                hovered: self.hovered,
                pressed: self.pressed,
                scale: self.scale,
                theme: cur_theme,
                style: self.style,
                embolden,
                backdrop: self.backdrop.as_ref(),
            };
            let frame =
                with_ui_font(|font| render_menu(&borrowed, &self.layout, font, opts)).flatten();
            if let Some(frame) = frame {
                let _ = unsafe { present_layered(self.hwnd, self.mem_dc, self.bits, &frame, None) };
            }
        }
        if let Some(sub) = self.active_sub.as_mut()
            && sub.needs_redraw
            && !sub.hwnd.is_invalid()
            && let Some(children) = self.submenus.get(sub.parent_idx).and_then(|s| s.as_ref())
        {
            sub.needs_redraw = false;
            let borrowed = borrow_items(children);
            let opts = MenuRender {
                hovered: sub.hovered,
                pressed: sub.pressed,
                scale: self.scale,
                theme: cur_theme,
                style: self.style,
                embolden,
                backdrop: sub.backdrop.as_ref(),
            };
            let frame =
                with_ui_font(|font| render_menu(&borrowed, &sub.layout, font, opts)).flatten();
            if let Some(frame) = frame {
                let _ = unsafe { present_layered(sub.hwnd, sub.mem_dc, sub.bits, &frame, None) };
            }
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
