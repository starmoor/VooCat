//! 设置面板的窗口归属判定、应用图标绑定、主题热刷新、类注册与生命周期守卫。

use std::{io, sync::atomic::Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GA_ROOTOWNER, GetAncestor, GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON,
    LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SYSTEM_METRICS_INDEX, SendMessageW, WM_SETICON, WNDCLASS_STYLES,
};
use windows::core::PCWSTR;

use crate::ui::{UiBrushes, UiFonts, apply_fonts_to_tree, theme};

use super::{ACTIVE, SETTINGS_HWND, handlers, with_active};

/// 判断给定窗口是否属于当前打开的设置面板，用于前景应用监控过滤。
pub(crate) fn is_settings_window(hwnd: HWND) -> bool {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 为顶层窗口加载并绑定内嵌资源图标（ID `1`）；宿主无图标资源时安静保留系统默认图标。
pub(crate) unsafe fn apply_app_icon(hwnd: HWND, inst: HINSTANCE) {
    const ICON_RES: PCWSTR = PCWSTR(core::ptr::without_provenance(1));
    let load_and_set =
        |kind: u32, cx_metric: SYSTEM_METRICS_INDEX, cy_metric: SYSTEM_METRICS_INDEX| {
            // SAFETY: `inst` 为当前进程模块句柄，`LR_SHARED` 由系统缓存并管理生命周期，不得手动 DestroyIcon。
            unsafe {
                let cx = GetSystemMetrics(cx_metric);
                let cy = GetSystemMetrics(cy_metric);
                let (w, h, flags) = if cx > 0 && cy > 0 {
                    (cx, cy, LR_SHARED)
                } else {
                    (0, 0, LR_DEFAULTSIZE | LR_SHARED)
                };
                if let Ok(handle) = LoadImageW(Some(inst), ICON_RES, IMAGE_ICON, w, h, flags)
                    && !handle.is_invalid()
                {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(handle.0 as isize)),
                    );
                }
            }
        };
    load_and_set(ICON_SMALL, SM_CXSMICON, SM_CYSMICON);
    load_and_set(ICON_BIG, SM_CXICON, SM_CYICON);
}

/// 系统主题或 UI 字体切换时热更新当前打开的设置面板。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let raw = SETTINGS_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    let Some((dpi, swap)) = with_active(|s| {
        s.brushes = UiBrushes::new();
        let swap = font_changed.then(|| {
            let old_h = s.fonts.handles();
            let next = UiFonts::new(s.dpi);
            let new_h = next.handles();
            (std::mem::replace(&mut s.fonts, next), old_h, new_h)
        });
        (s.dpi, swap)
    }) else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程设置面板。
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        theme::apply_tree_control_themes(hwnd);
        theme::redraw_window_tree(hwnd);
        let backdrop = theme::apply_sidebar_acrylic(
            hwnd,
            crate::ui::scale_dpi(super::sidebar::SIDEBAR_W, dpi),
        );
        with_active(|s| s.backdrop = backdrop);
    }
}

/// 保证无论正常关闭还是中途出错，窗口先销毁再释放字体/画刷与 ACTIVE 状态，永不锁死设置入口。
pub(super) struct DialogGuard {
    pub(super) hwnd: HWND,
}

impl Drop for DialogGuard {
    fn drop(&mut self) {
        SETTINGS_HWND.store(0, Ordering::Release);
        handlers::clear_model_results();
        handlers::clear_mod_results();
        if !self.hwnd.is_invalid() {
            // SAFETY: 句柄由本线程创建并独占持有。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        let _ = ACTIVE.try_with(|slot| {
            let _ = slot.try_borrow_mut().map(|mut g| g.take());
        });
    }
}

pub(super) unsafe fn register_class(class: &[u16], inst: HINSTANCE) -> io::Result<()> {
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(handlers::dialog_proc),
            HBRUSH::default(),
        )
    }
}

pub(super) unsafe fn register_right_pane_class(class: &[u16], inst: HINSTANCE) -> io::Result<()> {
    unsafe {
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(handlers::right_pane_proc),
            HBRUSH::default(),
        )
    }
}
