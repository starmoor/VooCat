//! macOS 15 风格自绘分层弹出菜单：支持一级与二级子菜单、Per-Monitor DPI、悬停胶囊与键盘导航。
//! 句柄同步登记到原子变量，供 `focus::foreground` 排除，避免把弹出菜单记入应用使用时长。
//! 子模块导航：弹出窗口句柄守卫 `guard`、活跃状态与子菜单重绘唤醒 `state`、消息与键鼠交互过程 `wndproc`。

mod guard;
mod state;
mod wndproc;

use std::{io, sync::atomic::Ordering};

use guard::MenuGuard;
use state::{ACTIVE_MENU, MENU_HWND, MenuState, OwnedItem, with_menu};
pub(crate) use state::{is_menu_window, refresh_appearance};
use whisker_core::geom::Rect;
use whisker_render::ui::menu::{
    MenuLayout, MenuRender, MenuStyle, blur_backdrop, parse_menu_tree, render_menu,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, GetForegroundWindow,
    GetMessageW, MSG, PostQuitMessage, SW_SHOW, SetForegroundWindow, ShowWindow, TranslateMessage,
    WNDCLASS_STYLES, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::{register_window_class, to_io, to_wide, window::create_dib};

use super::{
    dpi_for_point, dpi_scale, init_common_controls, present_layered, theme, with_ui_font,
    work_area_for_point,
};

pub(super) const MENU_CLASS: &str = "VooCatPopupMenu";

enum PopupAnchor {
    Cursor,
    BelowRect { rect: RECT, min_logical_w: f32 },
}

/// 在光标处弹出 macOS 15 风格菜单（支持 `"父项\t子项"` 二级菜单），自动适配当前字体套件的字号与行高比例。
/// 系统字体不可用时返回 `Ok(None)` 并由调用方决定是否回退原生菜单。
pub(crate) fn popup(owner: HWND, raw_items: &[&str]) -> io::Result<Option<Option<usize>>> {
    popup_impl(
        owner,
        raw_items,
        super::fonts::context_menu_style(),
        PopupAnchor::Cursor,
    )
}

/// 贴齐指定控件矩形下方弹出 macOS 15 风格下拉选择列表（用于自绘 `VooCatDropdown`）。
pub(crate) fn popup_anchored(
    owner: HWND,
    anchor: RECT,
    raw_items: &[&str],
    min_logical_w: f32,
) -> io::Result<Option<Option<usize>>> {
    popup_impl(
        owner,
        raw_items,
        super::fonts::dropdown_menu_style(),
        PopupAnchor::BelowRect {
            rect: anchor,
            min_logical_w,
        },
    )
}

fn popup_impl(
    owner: HWND,
    raw_items: &[&str],
    style: MenuStyle,
    anchor: PopupAnchor,
) -> io::Result<Option<Option<usize>>> {
    if raw_items.is_empty() {
        return Ok(Some(None));
    }
    if ACTIVE_MENU.with(|slot| slot.borrow().is_some()) {
        return Ok(Some(None));
    }
    init_common_controls();

    let tree = parse_menu_tree(raw_items);
    let owned: Vec<OwnedItem> = tree
        .root_items
        .iter()
        .zip(tree.root_raw_indices.iter())
        .map(|(it, &raw_index)| OwnedItem {
            label: it.label.to_string(),
            checked: it.checked,
            separator: it.separator,
            enabled: it.enabled,
            has_submenu: it.has_submenu,
            raw_index,
        })
        .collect();
    let submenus: Vec<Option<Vec<OwnedItem>>> = tree
        .submenus
        .iter()
        .map(|opt| {
            opt.as_ref().map(|children| {
                children
                    .iter()
                    .map(|(it, raw_idx)| OwnedItem {
                        label: it.label.to_string(),
                        checked: it.checked,
                        separator: it.separator,
                        enabled: it.enabled,
                        has_submenu: false,
                        raw_index: it.enabled.then_some(*raw_idx),
                    })
                    .collect()
            })
        })
        .collect();

    let (ref_x, ref_y) = match anchor {
        PopupAnchor::Cursor => {
            let mut cursor = POINT::default();
            // SAFETY: cursor 为本栈帧可写结构。
            unsafe {
                let _ = GetCursorPos(&mut cursor);
            }
            (cursor.x, cursor.y)
        }
        PopupAnchor::BelowRect { rect, .. } => {
            ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2)
        }
    };
    let dpi = dpi_for_point(ref_x, ref_y);
    let scale = dpi_scale(dpi);
    let work = work_area_for_point(ref_x, ref_y);
    let work_arr = [work.left, work.top, work.right, work.bottom];

    let cur_theme = theme::current();
    let embolden = super::fonts::menu_embolden();
    let Some(layout) = with_ui_font(|font| match anchor {
        PopupAnchor::Cursor => MenuLayout::compute_with_style(&tree.root_items, font, style),
        PopupAnchor::BelowRect { min_logical_w, .. } => {
            MenuLayout::compute_with_min_width(&tree.root_items, font, style, min_logical_w)
        }
    }) else {
        return Ok(None);
    };
    let (pw, ph) = layout.pixel_size(scale);
    let (win_x, win_y) = match anchor {
        PopupAnchor::Cursor => layout.place_in_work_area(ref_x, ref_y, work_arr, scale),
        PopupAnchor::BelowRect { rect, .. } => layout.place_below_anchor(
            [rect.left, rect.top, rect.right, rect.bottom],
            work_arr,
            scale,
        ),
    };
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
        render_menu(&tree.root_items, &layout, font, opts)
    })
    .flatten();
    let Some(initial_frame) = initial_frame else {
        return Ok(None);
    };

    let class = to_wide(MENU_CLASS);
    // SAFETY: 所有 Win32 句柄均交给 MenuGuard 成对释放。
    unsafe {
        let inst = GetModuleHandleW(None).map_err(to_io)?;
        let hi = HINSTANCE(inst.0);
        register_window_class(
            PCWSTR(class.as_ptr()),
            hi,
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
            Some(hi),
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
                inst: hi,
                mem_dc,
                bits,
                win_x,
                win_y,
                work: work_arr,
                items: owned,
                submenus,
                active_sub: None,
                pending_sub: None,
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
mod tests;
