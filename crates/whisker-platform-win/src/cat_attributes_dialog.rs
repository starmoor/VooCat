//! 原生 Win32「猫咪属性面板」弹窗：macOS 15 分组卡片风格，内置五套全局主题即时热切、双层心情、公开状态进度条、体态摘要与 Per-Monitor DPI 支持。
//! 子模块导航：几何布局与控件管理 `layout`；双缓冲卡片与进度条绘制 `paint`。

mod layout;
mod paint;

use std::{cell::RefCell, io};

use whisker_platform::cat_attributes::CatAttributesView;
use whisker_render::ui::UiThemePreset;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CBN_SELCHANGE, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW, IDCANCEL, IsDialogMessageW, MSG,
    PostQuitMessage, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT,
    WM_SETTINGCHANGE, WS_CAPTION, WS_CLIPCHILDREN, WS_SYSMENU,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        DM_GETDEFID, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree, apply_window_chrome,
        center_in_work, ctlcolor_btn, cursor_dpi_and_work, def_id_result, init_common_controls,
        outer_size_for_client, segmented, theme, widgets,
    },
};

use layout::{
    CLIENT_H, CLIENT_W, ID_CLOSE_BTN, ID_THEME_SEG, apply_layout, populate_controls,
    preset_from_index,
};
use paint::paint_dialog;

const DIALOG_CLASS: &str = "VooCatCatAttributesDialog";
const WIN_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

struct AttributesDialogState {
    dpi: i32,
    fonts: UiFonts,
    brushes: UiBrushes,
    view: CatAttributesView,
    initial_preset: UiThemePreset,
    selected_preset: UiThemePreset,
    done: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<AttributesDialogState>> = const { RefCell::new(None) };
}

struct DialogGuard {
    hwnd: HWND,
}

impl Drop for DialogGuard {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            // SAFETY: 模态窗口句柄归当前 UI 线程独占。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        ACTIVE.with(|slot| *slot.borrow_mut() = None);
    }
}

fn with_active<R>(f: impl FnOnce(&mut AttributesDialogState) -> R) -> Option<R> {
    ACTIVE
        .try_with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
        .ok()
        .flatten()
}

/// 打开模态「猫咪属性面板」弹窗；若用户在面板内切换了主题预设，返回新主题键名供上层持久化，否则返回 `None`。
pub fn show(view: &CatAttributesView) -> io::Result<Option<String>> {
    if ACTIVE.with(|slot| slot.borrow().is_some()) {
        return Ok(None);
    }
    init_common_controls();

    let initial_preset = UiThemePreset::parse(&view.ui_theme).unwrap_or_else(theme::preset);
    let _ = theme::set_preset(initial_preset);

    let class = to_wide(DIALOG_CLASS);
    let title = to_wide("猫咪属性");
    let (dpi, work) = cursor_dpi_and_work();
    let (width, height) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = center_in_work(width, height, work);

    // SAFETY: 窗口、字体与全局状态由 DialogGuard 统一负责成对销毁。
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
            *slot.borrow_mut() = Some(AttributesDialogState {
                dpi,
                fonts: UiFonts::new(dpi),
                brushes: UiBrushes::new(),
                view: view.clone(),
                initial_preset,
                selected_preset: initial_preset,
                done: false,
            });
        });
        let mut guard = DialogGuard {
            hwnd: HWND::default(),
        };
        let hwnd = CreateWindowExW(
            WIN_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WIN_STYLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
        .map_err(to_io)?;
        guard.hwnd = hwnd;
        apply_window_chrome(hwnd);
        crate::settings_dialog::apply_app_icon(hwnd, HINSTANCE(instance.0));

        let seg_fonts = ACTIVE.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|s| (s.fonts.body, s.fonts.semibold))
        });
        if let Some(fonts_pair) = seg_fonts {
            populate_controls(hwnd, HINSTANCE(instance.0), dpi, fonts_pair, initial_preset);
        }
        theme::apply_tree_control_themes(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);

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
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let changed = ACTIVE.with(|slot| {
            slot.borrow().as_ref().and_then(|s| {
                (s.selected_preset != s.initial_preset)
                    .then(|| s.selected_preset.as_str().to_string())
            })
        });
        drop(guard);
        Ok(changed)
    }
}

unsafe fn refresh_theme_chrome(hwnd: HWND) {
    with_active(|s| s.brushes = UiBrushes::new());
    unsafe {
        apply_window_chrome(hwnd);
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe fn handle_theme_switch(hwnd: HWND) {
    let Ok(seg) = (unsafe { GetDlgItem(Some(hwnd), ID_THEME_SEG) }) else {
        return;
    };
    let idx = unsafe { segmented::get_sel(seg) };
    let next = preset_from_index(idx);
    with_active(|s| s.selected_preset = next);
    let _ = theme::set_preset(next);
    unsafe { refresh_theme_chrome(hwnd) };
}

unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = ((wparam.0 & 0xFFFF) as i32).max(96);
    let suggested = unsafe { &*(lparam.0 as *const RECT) };
    let swap = with_active(|s| {
        s.dpi = new_dpi;
        let old_h = s.fonts.handles();
        let next = UiFonts::new(new_dpi);
        let new_h = next.handles();
        let pair = (next.body, next.semibold);
        (std::mem::replace(&mut s.fonts, next), old_h, new_h, pair)
    });
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if let Some((old_fonts, old_h, new_h, pair)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, new_dpi);
            apply_layout(hwnd, new_dpi, pair);
            drop(old_fonts);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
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
            with_active(|s| unsafe {
                paint_dialog(hwnd, s.dpi, &s.fonts, &s.view);
            });
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(IDCANCEL.0),
        WM_DRAWITEM if lparam.0 != 0 => {
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            let dpi = with_active(|s| s.dpi).unwrap_or(96);
            if unsafe { widgets::draw_owner_item(dis, dpi) } {
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORBTN => {
            let ctrl = HWND(lparam.0 as *mut core::ffi::c_void);
            with_active(|s| unsafe { ctlcolor_btn(ctrl, &s.brushes, SurfaceRole::Window) })
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            unsafe { handle_dpi_changed(hwnd, wparam, lparam) };
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            unsafe { refresh_theme_chrome(hwnd) };
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_THEME_SEG && code == CBN_SELCHANGE {
                unsafe { handle_theme_switch(hwnd) };
            } else if id == ID_CLOSE_BTN && code == BN_CLICKED {
                with_active(|s| s.done = true);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_active(|s| s.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }));
    res.unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}
