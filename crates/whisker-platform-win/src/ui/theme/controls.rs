//! Windows 主题外观应用：DWM 标题栏沉浸配色、控件 `DarkMode_Explorer` 主题、磨砂背板采集与底色画刷分发。

use std::{
    ffi::c_void,
    mem::size_of,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering},
};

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
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Controls::{COMBOBOXINFO, GetComboBoxInfo, SetWindowTheme};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GWL_STYLE, GetClassNameW, GetClientRect, GetWindowLongPtrW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WS_VSCROLL,
};
use windows::core::{BOOL, PCWSTR, s, w};

use crate::ui::{UiBrushes, dpi_scale, widgets::surface_role};

use super::{SurfaceRole, is_dark};

const DARK_EXPLORER: PCWSTR = w!("DarkMode_Explorer");
/// `DWMSBT_AUTO`（恢复 DWM 默认材质管理，避免 Win11 的 `DWMSBT_NONE` 拦截 SWCA）。
const DWMSBT_AUTO: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(0);
/// `DWMSBT_NONE`（关闭 Win11 系统材质）。
const DWMSBT_NONE: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(1);
/// `DWMSBT_TRANSIENTWINDOW`（Win11 22H2+ 原生实时 Acrylic 亚克力磨砂，失焦自动切纯色）。
const DWMSBT_ACRYLIC: DWM_SYSTEMBACKDROP_TYPE = DWM_SYSTEMBACKDROP_TYPE(3);
const ZERO_MARGINS: MARGINS = MARGINS {
    cxLeftWidth: 0,
    cxRightWidth: 0,
    cyTopHeight: 0,
    cyBottomHeight: 0,
};

/// 设置面板侧边栏材质调试模式（仅内存，供调试窗口实时切换对比 Win11 原生与 Win10 选项 A/B）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum SidebarBackdropMode {
    /// 自动：Win11 启用原生 Acrylic，Win10 自动回退纯色。
    AutoWin11 = 0,
    /// 选项 A：纯色不透明回退（最稳，零模糊开销）。
    SolidFallback = 1,
    /// 选项 B：Win10 兼容实时磨砂（`SetWindowCompositionAttribute`，拖动时暂切纯色防卡顿）。
    Win10Acrylic = 2,
}

impl SidebarBackdropMode {
    pub(crate) const ALL: [Self; 3] = [Self::AutoWin11, Self::SolidFallback, Self::Win10Acrylic];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::SolidFallback,
            2 => Self::Win10Acrylic,
            _ => Self::AutoWin11,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::AutoWin11 => "自动（Win11 原生）",
            Self::SolidFallback => "Win10 对比：纯色",
            Self::Win10Acrylic => "Win10 对比：磨砂",
        }
    }
}

static SIDEBAR_BACKDROP_MODE: AtomicU8 = AtomicU8::new(SidebarBackdropMode::AutoWin11 as u8);
static SWCA_ACTIVE_PATH: AtomicBool = AtomicBool::new(false);
static SWCA_SIDEBAR_PX: AtomicI32 = AtomicI32::new(0);

pub(crate) fn sidebar_backdrop_mode() -> SidebarBackdropMode {
    SidebarBackdropMode::from_index(SIDEBAR_BACKDROP_MODE.load(Ordering::Relaxed) as usize)
}

pub(crate) fn set_sidebar_backdrop_mode(mode: SidebarBackdropMode) {
    SIDEBAR_BACKDROP_MODE.store(mode as u8, Ordering::Relaxed);
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

/// 动态调用 `user32.dll!SetWindowCompositionAttribute` 启用或关闭 Win10 兼容 Acrylic 磨砂。
fn set_win10_acrylic(hwnd: HWND, enable: bool, dark: bool) -> bool {
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
    type SwcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;
    let Ok(hmod) = (unsafe { GetModuleHandleW(w!("user32.dll")) }) else {
        return false;
    };
    let Some(proc_addr) = (unsafe { GetProcAddress(hmod, s!("SetWindowCompositionAttribute")) })
    else {
        return false;
    };
    // SAFETY: `SetWindowCompositionAttribute` 在 Win10/11 `user32.dll` 中具有固定 stdcall 签名。
    let func: SwcaFn = unsafe { core::mem::transmute(proc_addr) };
    let mut policy = if enable {
        AccentPolicy {
            accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            accent_flags: 0,
            // `0xAABBGGRR`：约 40%（0x66）浅灰/深灰染色叠加 DWM 高斯模糊，确保磨砂穿透感清晰可见。
            gradient_color: if dark { 0x6624_2222 } else { 0x66F6_F3F3 },
            animation_id: 0,
        }
    } else {
        AccentPolicy {
            accent_state: ACCENT_DISABLED,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        }
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: (&mut policy as *mut AccentPolicy).cast::<c_void>(),
        cb_data: size_of::<AccentPolicy>(),
    };
    unsafe { func(hwnd, &mut data) != 0 }
}

/// 为顶层窗口应用 DWM 深浅沉浸标题栏、圆角与融合配色；不支持的属性静默忽略。
pub(crate) fn apply_window_chrome(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    let dark = is_dark();
    let theme = Theme::sequoia(dark);
    let set = |attr, val: u32| unsafe {
        let _ = DwmSetWindowAttribute(hwnd, attr, (&val as *const u32).cast::<c_void>(), 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    set(DWMWA_CAPTION_COLOR, colorref(theme.window_bg));
    set(DWMWA_TEXT_COLOR, colorref(theme.text_primary));
    set(DWMWA_BORDER_COLOR, colorref(theme.card_border_solid));
}

/// 按当前调试材质模式为设置面板应用侧边栏与标题栏材质：
/// - `AutoWin11`：Win11 启用原生实时 Acrylic（标题栏与左侧 `sidebar_px` 共享毛玻璃），Win10 自动纯色回退；
/// - `SolidFallback`（选项 A）：强制纯色回退与常规标题栏；
/// - `Win10Acrylic`（选项 B）：强制走 `SetWindowCompositionAttribute` 实时亚克力，拖动时由 `set_sidebar_drag_pause` 暂切纯色防卡顿。
pub(crate) fn apply_sidebar_acrylic(hwnd: HWND, sidebar_px: i32) -> bool {
    if hwnd.is_invalid() || sidebar_px <= 0 {
        return false;
    }
    let dark = is_dark();
    let set_backdrop = |val: DWM_SYSTEMBACKDROP_TYPE| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&val as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
        .is_ok()
    };
    match sidebar_backdrop_mode() {
        SidebarBackdropMode::SolidFallback => {
            SWCA_ACTIVE_PATH.store(false, Ordering::Relaxed);
            let _ = set_win10_acrylic(hwnd, false, dark);
            let _ = set_backdrop(DWMSBT_NONE);
            let _ = unsafe { DwmExtendFrameIntoClientArea(hwnd, &ZERO_MARGINS) };
            apply_window_chrome(hwnd);
            false
        }
        SidebarBackdropMode::Win10Acrylic => {
            // 使用 DWMSBT_AUTO 避免 Win11 上 DWMSBT_NONE 压制激活态 SWCA，并用左边缘扩展隔离玻璃区。
            let _ = set_backdrop(DWMSBT_AUTO);
            apply_window_chrome(hwnd);
            let margins = MARGINS {
                cxLeftWidth: sidebar_px,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            };
            let _ = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) };
            let ok = set_win10_acrylic(hwnd, true, dark);
            SWCA_SIDEBAR_PX.store(sidebar_px, Ordering::Relaxed);
            SWCA_ACTIVE_PATH.store(ok, Ordering::Relaxed);
            ok
        }
        SidebarBackdropMode::AutoWin11 => {
            SWCA_ACTIVE_PATH.store(false, Ordering::Relaxed);
            let _ = set_win10_acrylic(hwnd, false, dark);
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
            let backdrop_ok = set_backdrop(DWMSBT_ACRYLIC);
            if !backdrop_ok {
                // 非 Win11（Win10）自动走 SWCA 实时磨砂，失败再退纯色。
                apply_window_chrome(hwnd);
                let margins = MARGINS {
                    cxLeftWidth: sidebar_px,
                    cxRightWidth: 0,
                    cyTopHeight: 0,
                    cyBottomHeight: 0,
                };
                if set_win10_acrylic(hwnd, true, dark) {
                    let _ = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) };
                    SWCA_SIDEBAR_PX.store(sidebar_px, Ordering::Relaxed);
                    SWCA_ACTIVE_PATH.store(true, Ordering::Relaxed);
                    return true;
                }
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
    }
}

/// Win10 兼容磨砂路径在激活/失焦或拖动窗口时切换 SWCA，并同步收放 DWM 左玻璃边距。
pub(crate) fn set_sidebar_swca_active(hwnd: HWND, enable: bool) -> Option<bool> {
    if hwnd.is_invalid() || !SWCA_ACTIVE_PATH.load(Ordering::Relaxed) {
        return None;
    }
    let dark = is_dark();
    if enable {
        let px = SWCA_SIDEBAR_PX.load(Ordering::Relaxed).max(0);
        let margins = MARGINS {
            cxLeftWidth: px,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        };
        let _ = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) };
        Some(set_win10_acrylic(hwnd, true, dark))
    } else {
        let _ = set_win10_acrylic(hwnd, false, dark);
        let _ = unsafe { DwmExtendFrameIntoClientArea(hwnd, &ZERO_MARGINS) };
        Some(false)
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
            || class == "VooCatDebugScrollPane"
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
