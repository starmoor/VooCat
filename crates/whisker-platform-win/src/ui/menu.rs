//! macOS 15 风格自绘分层弹出菜单：替代复古 `TrackPopupMenuEx`，支持 Per-Monitor DPI、悬停胶囊与键盘导航。
//! 句柄同步登记到原子变量，供 `focus::foreground` 排除，避免把弹出菜单记入应用使用时长。
//! 子模块导航：消息与键鼠交互过程 `wndproc`。

mod wndproc;

use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_core::geom::Rect;
use whisker_render::{
    frame::Frame,
    ui::menu::{
        MenuItem, MenuLayout, MenuRender, MenuStyle, blur_backdrop, parse_items, render_menu,
    },
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteDC, DeleteObject, HBITMAP, HBRUSH, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, GetForegroundWindow,
    GetMessageW, MSG, PostMessageW, PostQuitMessage, SW_SHOW, SetForegroundWindow, ShowWindow,
    TranslateMessage, WM_NULL, WNDCLASS_STYLES, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::PCWSTR;

use crate::{register_window_class, to_io, to_wide, window::create_dib};

use super::{
    dpi_for_point, dpi_scale, init_common_controls, present_layered, theme, with_ui_font,
    work_area_for_point,
};

const MENU_CLASS: &str = "VooCatPopupMenu";

static MENU_HWND: AtomicIsize = AtomicIsize::new(0);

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

struct OwnedItem {
    label: String,
    checked: bool,
    separator: bool,
    enabled: bool,
}

pub(super) struct MenuState {
    hwnd: HWND,
    mem_dc: HDC,
    bits: *mut core::ffi::c_void,
    items: Vec<OwnedItem>,
    pub(super) layout: MenuLayout,
    style: MenuStyle,
    pub(super) scale: f32,
    backdrop: Option<Frame>,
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

    fn redraw(&mut self) {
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
            embolden: super::fonts::menu_embolden(),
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
    static ACTIVE_MENU: RefCell<Option<MenuState>> = const { RefCell::new(None) };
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

struct MenuGuard {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    owner: HWND,
    previous_fg: HWND,
}

impl Drop for MenuGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_MENU.try_with(|slot| {
            let _ = slot.try_borrow_mut().map(|mut g| g.take());
        });
        MENU_HWND.store(0, Ordering::Relaxed);
        // SAFETY: 所有句柄均由 popup() 在主 UI 线程创建并独占持有。
        unsafe {
            if !self.hwnd.is_invalid() && GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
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
            if !self.owner.is_invalid() {
                let _ = PostMessageW(Some(self.owner), WM_NULL, WPARAM(0), LPARAM(0));
            }
            let fg = GetForegroundWindow();
            if !self.previous_fg.is_invalid()
                && self.previous_fg != self.owner
                && (fg == self.owner || fg == self.hwnd)
            {
                let _ = SetForegroundWindow(self.previous_fg);
            }
        }
    }
}

/// 在光标处弹出 macOS 15 风格菜单。系统字体不可用时返回 `Ok(None)` 并由调用方决定是否回退原生菜单。
pub(crate) fn popup(owner: HWND, raw_items: &[&str]) -> io::Result<Option<Option<usize>>> {
    if raw_items.is_empty() {
        return Ok(Some(None));
    }
    if ACTIVE_MENU.with(|slot| slot.borrow().is_some()) {
        return Ok(Some(None));
    }
    init_common_controls();

    let parsed = parse_items(raw_items);
    let owned: Vec<OwnedItem> = parsed
        .iter()
        .map(|it| OwnedItem {
            label: it.label.to_string(),
            checked: it.checked,
            separator: it.separator,
            enabled: it.enabled,
        })
        .collect();
    let mut cursor = POINT::default();
    // SAFETY: cursor 为本栈帧可写结构。
    unsafe {
        let _ = GetCursorPos(&mut cursor);
    }
    let dpi = dpi_for_point(cursor.x, cursor.y);
    let scale = dpi_scale(dpi);
    let work = work_area_for_point(cursor.x, cursor.y);

    let style = MenuStyle::default();
    let cur_theme = theme::current();
    let embolden = super::fonts::menu_embolden();
    let Some(layout) = with_ui_font(|font| MenuLayout::compute_with_style(&parsed, font, style))
    else {
        return Ok(None);
    };
    let (pw, ph) = layout.pixel_size(scale);
    let (win_x, win_y) = layout.place_in_work_area(
        cursor.x,
        cursor.y,
        [work.left, work.top, work.right, work.bottom],
        scale,
    );
    let backdrop = crate::capture::capture_region(Rect::new(win_x, win_y, pw as i32, ph as i32))
        .ok()
        .map(|raw| blur_backdrop(&raw, scale));
    let initial_frame = with_ui_font(|font| {
        let opts = MenuRender {
            hovered: None,
            pressed: None,
            scale,
            theme: cur_theme,
            style,
            embolden,
            backdrop: backdrop.as_ref(),
        };
        render_menu(&parsed, &layout, font, opts)
    })
    .flatten();
    let Some(initial_frame) = initial_frame else {
        return Ok(None);
    };

    let class = to_wide(MENU_CLASS);
    // SAFETY: 所有 Win32 句柄均交给 MenuGuard 成对释放。
    unsafe {
        let inst = GetModuleHandleW(None).map_err(to_io)?;
        register_window_class(
            PCWSTR(class.as_ptr()),
            HINSTANCE(inst.0),
            WNDCLASS_STYLES(0),
            Some(wndproc::menu_wndproc),
            HBRUSH::default(),
        )?;
        let previous_fg = GetForegroundWindow();
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            win_x,
            win_y,
            pw as i32,
            ph as i32,
            Some(owner),
            None,
            Some(HINSTANCE(inst.0)),
            None,
        )
        .map_err(to_io)?;
        let (mem_dc, bitmap, old_bitmap, bits) = match create_dib(pw as i32, ph as i32) {
            Ok(dib) => dib,
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
        };
        let _guard = MenuGuard {
            hwnd,
            mem_dc,
            bitmap,
            old_bitmap,
            owner,
            previous_fg,
        };
        MENU_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        present_layered(hwnd, mem_dc, bits, &initial_frame, Some((win_x, win_y)))?;

        ACTIVE_MENU.with(|slot| {
            *slot.borrow_mut() = Some(MenuState {
                hwnd,
                mem_dc,
                bits,
                items: owned,
                layout,
                style,
                scale,
                backdrop,
                hovered: None,
                pressed: None,
                picked: None,
                done: false,
                armed: false,
                needs_redraw: false,
            });
        });

        let _ = SetForegroundWindow(owner);
        let _ = SetForegroundWindow(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetFocus(Some(hwnd));
        SetCapture(hwnd);
        with_menu(|m| m.armed = true);

        let mut msg = MSG::default();
        while !ACTIVE_MENU.with(|slot| slot.borrow().as_ref().is_none_or(|m| m.done)) {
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
            with_menu(MenuState::redraw);
        }
        let picked = ACTIVE_MENU.with(|slot| slot.borrow().as_ref().and_then(|m| m.picked));
        Ok(Some(picked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_ui_font_allows_reading_font_state_and_rendering_menu_without_panic() {
        let parsed = parse_items(&["聊一句…", "-", "[x] 静音", "退出"]);
        let style = MenuStyle::default();
        let cur_theme = theme::current();
        let emb_outer = super::super::fonts::menu_embolden();
        let _ = with_ui_font(|font| {
            // 即使回调内再次读取 FONT_MGR 只读访问器也不得触发 RefCell 重入 panic。
            let emb_inner = super::super::fonts::menu_embolden();
            assert_eq!(emb_outer, emb_inner);
            assert!(!super::super::fonts::active_face().is_empty());
            assert!(super::super::fonts::active_weight() >= 300);
            let layout = MenuLayout::compute_with_style(&parsed, font, style);
            let opts = MenuRender {
                hovered: Some(0),
                pressed: None,
                scale: 1.5,
                theme: cur_theme,
                style,
                embolden: emb_inner,
                backdrop: None,
            };
            assert!(render_menu(&parsed, &layout, font, opts).is_some());
        });
    }
}
