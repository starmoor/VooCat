//! Windows 主题外观应用：DWM 标题栏沉浸配色、控件 `DarkMode_Explorer` 主题、磨砂背板采集与底色画刷分发。

use std::{ffi::c_void, mem::size_of};

use whisker_core::geom::Rect;
use whisker_render::{
    frame::Frame,
    ui::{Theme, colorref, menu::blur_backdrop},
};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Controls::{COMBOBOXINFO, GetComboBoxInfo, SetWindowTheme};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GWL_STYLE, GetClassNameW, GetClientRect, GetWindowLongPtrW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WS_VSCROLL,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::ui::{UiBrushes, dpi_scale, widgets::surface_role};

use super::{SurfaceRole, is_dark};

const DARK_EXPLORER: PCWSTR = w!("DarkMode_Explorer");
/// `DWMSBT_TRANSIENTWINDOW`（Win11 22H2+ 原生实时 Acrylic 亚克力磨砂，失焦自动切纯色）。
const DWMSBT_ACRYLIC: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(3);

/// 为顶层窗口应用 DWM 深浅沉浸标题栏、圆角与融合配色；按系统版本能力位门控，Win7 跳过无效调用。
pub(crate) fn apply_window_chrome(hwnd: HWND) {
    if hwnd.is_invalid() || !crate::compat::supports_dark_titlebar() {
        return;
    }
    let dark = is_dark();
    let set = |attr, val: u32| unsafe {
        let _ = DwmSetWindowAttribute(hwnd, attr, (&val as *const u32).cast::<c_void>(), 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    if !crate::compat::supports_system_backdrop() {
        return;
    }
    let theme = Theme::sequoia(dark);
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    set(DWMWA_CAPTION_COLOR, colorref(theme.window_bg));
    set(DWMWA_TEXT_COLOR, colorref(theme.text_primary));
    set(DWMWA_BORDER_COLOR, colorref(theme.card_border_solid));
}

/// 为设置面板启用 Win11 原生实时 Acrylic 磨砂：顶部标题栏与左侧 `sidebar_px` 边栏共享连续实时毛玻璃，
/// 失焦自动切纯色，右侧内容区保持纯白/纯黑不透明；Win7/Win10 或 DWM 关闭时自动回退 `apply_window_chrome` 并返回 `false`。
pub(crate) fn apply_sidebar_acrylic(hwnd: HWND, sidebar_px: i32) -> bool {
    if hwnd.is_invalid() || sidebar_px <= 0 {
        return false;
    }
    if !crate::compat::supports_system_backdrop() {
        apply_window_chrome(hwnd);
        return false;
    }
    let dark = is_dark();
    let theme = Theme::sequoia(dark);
    let set_u32 = |attr, val: u32| unsafe {
        DwmSetWindowAttribute(hwnd, attr, (&val as *const u32).cast::<c_void>(), 4)
    };
    let _ = set_u32(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    let _ = set_u32(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    let _ = set_u32(DWMWA_TEXT_COLOR, colorref(theme.text_primary));
    let _ = set_u32(DWMWA_BORDER_COLOR, colorref(theme.card_border_solid));
    // 清除自定义标题栏纯色覆盖，让标题栏与左侧边栏共享同一块连续实时 Acrylic 材质。
    let _ = set_u32(DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
    let backdrop = DWMSBT_ACRYLIC;
    let backdrop_ok = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    }
    .is_ok();
    if !backdrop_ok {
        apply_window_chrome(hwnd);
        return false;
    }
    let margins = MARGINS {
        cxLeftWidth: sidebar_px,
        cxRightWidth: 0,
        cyTopHeight: 0,
        cyBottomHeight: 0,
    };
    if unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }.is_ok() {
        true
    } else {
        apply_window_chrome(hwnd);
        false
    }
}

/// 为整窗启用 Win11 22H2+ 原生实时 Acrylic 亚克力磨砂（`DWMSBT_TRANSIENTWINDOW` + 整窗玻璃扩展）。
/// Win7/Win10 或 DWM 关闭时自动回退 `apply_window_chrome` 并返回 `false`，避免无 Aero 主题下发黑。
pub(crate) fn apply_window_acrylic(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    if !crate::compat::supports_system_backdrop() {
        apply_window_chrome(hwnd);
        return false;
    }
    let dark = is_dark();
    let theme = Theme::sequoia(dark);
    let set_u32 = |attr, val: u32| unsafe {
        DwmSetWindowAttribute(hwnd, attr, (&val as *const u32).cast::<c_void>(), 4)
    };
    let _ = set_u32(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    let _ = set_u32(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    let _ = set_u32(DWMWA_TEXT_COLOR, colorref(theme.text_primary));
    let _ = set_u32(DWMWA_BORDER_COLOR, colorref(theme.card_border_solid));
    let _ = set_u32(DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
    let backdrop = DWMSBT_ACRYLIC;
    let backdrop_ok = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    }
    .is_ok();
    if !backdrop_ok {
        apply_window_chrome(hwnd);
        return false;
    }
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    if unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }.is_ok() {
        true
    } else {
        apply_window_chrome(hwnd);
        false
    }
}

/// 为带滚动条或列表框的 Win32 控件应用 `DarkMode_Explorer`（浅色时恢复默认主题）。
pub(crate) unsafe fn apply_control_theme(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    let dark = is_dark();
    // SAFETY: 句柄为当前 UI 线程的本进程控件，`PCWSTR` 为静态常量或空指针。
    unsafe {
        if dark {
            let _ = SetWindowTheme(hwnd, DARK_EXPLORER, None);
        } else {
            let _ = SetWindowTheme(hwnd, PCWSTR::null(), PCWSTR::null());
        }
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// 遍历子控件树，对列表框、组合框、滚动视口及带垂直滚动条的编辑框同步 `DarkMode_Explorer`。
pub(crate) unsafe fn apply_tree_control_themes(root: HWND) {
    if root.is_invalid() {
        return;
    }
    // SAFETY: 回调捕获异常不跨 FFI 展开，仅对本进程子控件更新主题。
    unsafe {
        let _ = EnumChildWindows(Some(root), Some(enum_theme_cb), LPARAM(0));
    }
}

unsafe extern "system" fn enum_theme_cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    let _ = std::panic::catch_unwind(|| unsafe {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        if len == 0 {
            return;
        }
        let class = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
        let is_combo = class.eq_ignore_ascii_case("ComboBox");
        let needs_theme = if is_combo
            || class.eq_ignore_ascii_case("ListBox")
            || class.eq_ignore_ascii_case("ScrollBar")
            || class == crate::ui::scroll_pane::SCROLL_PANE_CLASS
        {
            true
        } else if class.eq_ignore_ascii_case("Edit") {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            (style & WS_VSCROLL.0) != 0
        } else {
            false
        };
        if needs_theme {
            apply_control_theme(hwnd);
        }
        if is_combo {
            let mut cbi = COMBOBOXINFO {
                cbSize: size_of::<COMBOBOXINFO>() as u32,
                ..Default::default()
            };
            if GetComboBoxInfo(hwnd, &mut cbi).is_ok() && !cbi.hwndList.is_invalid() {
                apply_control_theme(cbi.hwndList);
            }
        }
    });
    BOOL(1)
}

/// 在浮窗 `ShowWindow` 之前截取其客户区背后的桌面画面并做高斯模糊，供磨砂背板复用。
pub(crate) fn capture_blurred_backdrop(hwnd: HWND, dpi: i32) -> Option<Frame> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut rc = RECT::default();
    let mut pt = POINT::default();
    // SAFETY: 仅查询同线程窗口客户区矩形与屏幕原点。
    unsafe {
        GetClientRect(hwnd, &mut rc).ok()?;
        if !ClientToScreen(hwnd, &mut pt).as_bool() {
            return None;
        }
    }
    let pw = rc.right.saturating_sub(rc.left);
    let ph = rc.bottom.saturating_sub(rc.top);
    if pw <= 0 || ph <= 0 {
        return None;
    }
    let raw = crate::capture::capture_region(Rect::new(pt.x, pt.y, pw, ph)).ok()?;
    Some(blur_backdrop(&raw, dpi_scale(dpi)))
}

/// 刷新顶层窗口标题栏 chrome、非客户区边框与全部子控件重绘。
pub(crate) unsafe fn redraw_window_tree(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    apply_window_chrome(hwnd);
    unsafe {
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        );
    }
}

/// 统一处理 `WM_CTLCOLORBTN`：按自绘控件绑定的父表面角色返回精确底色画刷，避免系统默认灰底闪烁外直角。
pub(crate) unsafe fn ctlcolor_btn(
    ctrl: HWND,
    brushes: &UiBrushes,
    fallback: SurfaceRole,
) -> windows::Win32::Foundation::LRESULT {
    let role = unsafe { surface_role(ctrl) }.unwrap_or(fallback);
    windows::Win32::Foundation::LRESULT(role.brush(brushes).0 as isize)
}
