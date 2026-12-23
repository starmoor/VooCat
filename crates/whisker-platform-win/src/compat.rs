//! Win32 动态符号加载与 Windows 7+ 版本/DWM 能力探测降级层，彻底消除高版本 DLL 静态导入。
//! 所有 Win8.1/Win10/Win11 API 均经 `OnceLock` + `GetModuleHandleW`/`LoadLibraryW` + `GetProcAddress` 延迟解析。

use std::{ffi::c_void, mem::size_of, sync::OnceLock};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HMODULE, HWND, RECT};
use windows::Win32::Graphics::Dwm::DwmIsCompositionEnabled;
use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, HMONITOR, LOGPIXELSX, ReleaseDC};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{AdjustWindowRectEx, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{PCSTR, PCWSTR, s, w};

const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2_RAW: *mut c_void = -4isize as *mut c_void;
const PROCESS_PER_MONITOR_DPI_AWARE_RAW: u32 = 2;
const MDT_EFFECTIVE_DPI_RAW: u32 = 0;
const E_ACCESSDENIED_HR: i32 = 0x8007_0005u32 as i32;

type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
type SetProcessDpiAwarenessContextFn = unsafe extern "system" fn(*mut c_void) -> i32;
type SetProcessDpiAwarenessFn = unsafe extern "system" fn(u32) -> i32;
type SetProcessDpiAwareFn = unsafe extern "system" fn() -> i32;
type AdjustWindowRectExForDpiFn = unsafe extern "system" fn(*mut RECT, u32, i32, u32, u32) -> i32;
type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
type GetDpiForMonitorFn = unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;

#[repr(C)]
struct RtlOsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

static WIN_VERSION: OnceLock<(u32, u32, u32)> = OnceLock::new();
static FN_SET_DPI_CTX: OnceLock<Option<SetProcessDpiAwarenessContextFn>> = OnceLock::new();
static FN_SET_DPI_SHCORE: OnceLock<Option<SetProcessDpiAwarenessFn>> = OnceLock::new();
static FN_SET_DPI_LEGACY: OnceLock<Option<SetProcessDpiAwareFn>> = OnceLock::new();
static FN_ADJUST_RECT_DPI: OnceLock<Option<AdjustWindowRectExForDpiFn>> = OnceLock::new();
static FN_GET_DPI_WINDOW: OnceLock<Option<GetDpiForWindowFn>> = OnceLock::new();
static FN_GET_DPI_MONITOR: OnceLock<Option<GetDpiForMonitorFn>> = OnceLock::new();

/// 获取已加载模块句柄；若尚未加载则尝试 `LoadLibraryW`（系统 DLL 驻留整个进程生命周期）。
fn resolve_module(name: PCWSTR, allow_load: bool) -> Option<HMODULE> {
    // SAFETY: `name` 为静态以 0 结尾的 UTF-16 系统 DLL 名称。
    unsafe {
        if let Ok(h) = GetModuleHandleW(name)
            && !h.is_invalid()
        {
            return Some(h);
        }
        if allow_load
            && let Ok(h) = LoadLibraryW(name)
            && !h.is_invalid()
        {
            return Some(h);
        }
    }
    None
}

/// 从指定系统 DLL 动态解析导出符号原始地址。
fn resolve_raw(module: PCWSTR, symbol: PCSTR, allow_load: bool) -> Option<usize> {
    let hmod = resolve_module(module, allow_load)?;
    // SAFETY: `hmod` 为有效系统模块句柄，`symbol` 为静态以 0 结尾的 ASCII 符号名。
    let proc = unsafe { GetProcAddress(hmod, symbol) }?;
    Some(proc as usize)
}

/// 获取真实 Windows `(major, minor, build)` 版本号（调用 `ntdll!RtlGetVersion`，不受 manifest 伪装影响）。
/// 失败时保守回落 `(6, 1, 7601)` 按 Windows 7 SP1 处理。
pub(crate) fn windows_version() -> (u32, u32, u32) {
    *WIN_VERSION.get_or_init(|| {
        let Some(addr) = resolve_raw(w!("ntdll.dll"), s!("RtlGetVersion"), false) else {
            return (6, 1, 7601);
        };
        // SAFETY: `ntdll.dll!RtlGetVersion` 遵循 `RtlGetVersionFn` 的 `stdcall/system` ABI；结构体已填 `dw_os_version_info_size`。
        let func: RtlGetVersionFn = unsafe { std::mem::transmute(addr) };
        let mut info = RtlOsVersionInfoW {
            dw_os_version_info_size: size_of::<RtlOsVersionInfoW>() as u32,
            dw_major_version: 0,
            dw_minor_version: 0,
            dw_build_number: 0,
            dw_platform_id: 0,
            sz_csd_version: [0u16; 128],
        };
        let status = unsafe { func(&mut info) };
        if status == 0 && info.dw_major_version > 0 {
            (
                info.dw_major_version,
                info.dw_minor_version,
                info.dw_build_number,
            )
        } else {
            (6, 1, 7601)
        }
    })
}

/// 查询桌面窗口管理器（DWM）合成是否开启；Win7 无 Aero / Classic 主题或调用失败时返回 `false`。
pub(crate) fn is_dwm_composition_enabled() -> bool {
    // SAFETY: 只读查询系统 DWM 合成开关。
    unsafe { DwmIsCompositionEnabled() }
        .map(|b| b.as_bool())
        .unwrap_or(false)
}

/// 是否支持 Win11 22000+ 系统背景材质（Acrylic/Mica）与圆角/着色 Chrome（同时要求 DWM 合成开启）。
pub(crate) fn supports_system_backdrop() -> bool {
    let (major, _, build) = windows_version();
    major >= 10 && build >= 22000 && is_dwm_composition_enabled()
}

/// 是否支持深色沉浸标题栏（Win10 1809 / build 17763+）。
pub(crate) fn supports_dark_titlebar() -> bool {
    let (major, _, build) = windows_version();
    major >= 10 && build >= 17763
}

/// 是否支持 `DWMWA_CLOAKED` 窗口隐藏属性查询（Win8 / 6.2+；Win7 恒返回 `false`）。
pub(crate) fn supports_window_cloaking() -> bool {
    let (major, minor, _) = windows_version();
    major > 6 || (major == 6 && minor >= 2)
}

/// 按 `PMv2 -> shcore PMv1 -> user32 SystemAware` 三级降级链启用进程 DPI 感知，返回实际生效层级标签。
pub(crate) fn enable_dpi_awareness() -> &'static str {
    let pmv2 = *FN_SET_DPI_CTX.get_or_init(|| {
        let addr = resolve_raw(w!("user32.dll"), s!("SetProcessDpiAwarenessContext"), false)?;
        // SAFETY: `user32!SetProcessDpiAwarenessContext` 匹配 `SetProcessDpiAwarenessContextFn` ABI。
        Some(unsafe { std::mem::transmute::<usize, SetProcessDpiAwarenessContextFn>(addr) })
    });
    if let Some(func) = pmv2 {
        // SAFETY: 传入标准 `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` 伪句柄常量。
        let ok = unsafe { func(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2_RAW) };
        if ok != 0 || unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            return "per-monitor-v2";
        }
    }

    let pmv1 = *FN_SET_DPI_SHCORE.get_or_init(|| {
        let addr = resolve_raw(w!("shcore.dll"), s!("SetProcessDpiAwareness"), true)?;
        // SAFETY: `shcore!SetProcessDpiAwareness` 匹配 `SetProcessDpiAwarenessFn` ABI。
        Some(unsafe { std::mem::transmute::<usize, SetProcessDpiAwarenessFn>(addr) })
    });
    if let Some(func) = pmv1 {
        // SAFETY: 传入 `PROCESS_PER_MONITOR_DPI_AWARE (2)`。
        let hr = unsafe { func(PROCESS_PER_MONITOR_DPI_AWARE_RAW) };
        if hr == 0 || hr == E_ACCESSDENIED_HR {
            return "per-monitor-v1";
        }
    }

    let legacy = *FN_SET_DPI_LEGACY.get_or_init(|| {
        let addr = resolve_raw(w!("user32.dll"), s!("SetProcessDPIAware"), false)?;
        // SAFETY: `user32!SetProcessDPIAware` 匹配 `SetProcessDpiAwareFn` ABI。
        Some(unsafe { std::mem::transmute::<usize, SetProcessDpiAwareFn>(addr) })
    });
    if let Some(func) = legacy {
        // SAFETY: 无参数 Win32 DPI 感知开关。
        if unsafe { func() } != 0 {
            return "system-aware";
        }
    }

    "unaware"
}

/// 按指定 DPI 将客户区矩形换算为窗口外框矩形；优先 `AdjustWindowRectExForDpi`，缺失时回退 `AdjustWindowRectEx`。
pub(crate) fn adjust_window_rect_for_dpi(
    rect: &mut RECT,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: u32,
) -> bool {
    let for_dpi = *FN_ADJUST_RECT_DPI.get_or_init(|| {
        let addr = resolve_raw(w!("user32.dll"), s!("AdjustWindowRectExForDpi"), false)?;
        // SAFETY: `user32!AdjustWindowRectExForDpi` 匹配 `AdjustWindowRectExForDpiFn` ABI。
        Some(unsafe { std::mem::transmute::<usize, AdjustWindowRectExForDpiFn>(addr) })
    });
    if let Some(func) = for_dpi {
        // SAFETY: `rect` 为有效可写引用，`bMenu` 为 `0 (FALSE)`。
        return unsafe { func(rect, style.0, 0, ex_style.0, dpi.max(96)) } != 0;
    }
    // SAFETY: `rect` 为有效可写引用，回退到 Win7 兼容的 `AdjustWindowRectEx`。
    unsafe { AdjustWindowRectEx(rect, style, false, ex_style) }.is_ok()
}

/// 查询指定窗口的有效 DPI（至少 96）；优先 `GetDpiForWindow`，缺失时回退 `GetDeviceCaps(LOGPIXELSX)`。
pub(crate) fn dpi_for_window(hwnd: HWND) -> i32 {
    if hwnd.is_invalid() {
        return 96;
    }
    let get_dpi = *FN_GET_DPI_WINDOW.get_or_init(|| {
        let addr = resolve_raw(w!("user32.dll"), s!("GetDpiForWindow"), false)?;
        // SAFETY: `user32!GetDpiForWindow` 匹配 `GetDpiForWindowFn` ABI。
        Some(unsafe { std::mem::transmute::<usize, GetDpiForWindowFn>(addr) })
    });
    if let Some(func) = get_dpi {
        // SAFETY: `hwnd` 已校验非无效句柄。
        let dpi = unsafe { func(hwnd) } as i32;
        if dpi > 0 {
            return dpi.max(96);
        }
    }
    gdi_dpi_for_hwnd(Some(hwnd))
}

/// 查询指定显示器的有效 DPI（至少 96）；优先 `shcore!GetDpiForMonitor`，缺失时回退桌面 DC `LOGPIXELSX`。
pub(crate) fn dpi_for_monitor(mon: HMONITOR) -> i32 {
    if !mon.is_invalid() {
        let get_mon_dpi = *FN_GET_DPI_MONITOR.get_or_init(|| {
            let addr = resolve_raw(w!("shcore.dll"), s!("GetDpiForMonitor"), true)?;
            // SAFETY: `shcore!GetDpiForMonitor` 匹配 `GetDpiForMonitorFn` ABI。
            Some(unsafe { std::mem::transmute::<usize, GetDpiForMonitorFn>(addr) })
        });
        if let Some(func) = get_mon_dpi {
            let (mut dx, mut dy) = (96u32, 96u32);
            // SAFETY: `mon` 已校验有效，`dx`/`dy` 为本栈帧可写输出参数。
            if unsafe { func(mon, MDT_EFFECTIVE_DPI_RAW, &mut dx, &mut dy) } == 0 && dx > 0 {
                return (dx as i32).max(96);
            }
        }
    }
    gdi_dpi_for_hwnd(None)
}

fn gdi_dpi_for_hwnd(hwnd: Option<HWND>) -> i32 {
    // SAFETY: `GetDC` 与 `ReleaseDC` 成对调用，避免 GDI DC 句柄泄漏。
    unsafe {
        let hdc = GetDC(hwnd);
        if hdc.is_invalid() {
            return 96;
        }
        let dpi = GetDeviceCaps(Some(hdc), LOGPIXELSX);
        let _ = ReleaseDC(hwnd, hdc);
        dpi.max(96)
    }
}
