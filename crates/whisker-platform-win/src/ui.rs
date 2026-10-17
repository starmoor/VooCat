//! Windows 共享 macOS 15 风格 UI 基础设施：Per-Monitor DPI 缩放、目标显示器工作区、系统字体缓存与 DWM 窗口外观。

use std::{cell::RefCell, io, mem::size_of, sync::Once};

use whisker_render::{frame::Frame, text::Font};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, HDC, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::Controls::{
    ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW, ULW_ALPHA,
    UpdateLayeredWindow,
};

use crate::to_io;

pub(crate) mod menu;

static COMMON_CONTROLS: Once = Once::new();

thread_local! {
    /// 延迟加载并缓存的系统 UI 字体（内存映射共享页，避免每次弹出菜单重复打开 `msyh.ttc`）。
    static UI_FONT: RefCell<Option<Option<Font>>> = const { RefCell::new(None) };
}

/// 确保已初始化 ComCtl32 标准控件（仅执行一次）。
pub(crate) fn init_common_controls() {
    COMMON_CONTROLS.call_once(|| {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        // SAFETY: 结构体大小与标志均为只读常量，可在 UI 线程重复安全调用。
        unsafe {
            let _ = InitCommonControlsEx(&icc);
        }
    });
}

/// 将逻辑像素按指定 DPI（96 为 1.0）四舍五入换算为物理像素。
pub(crate) fn scale_dpi(logical: i32, dpi: i32) -> i32 {
    let d = dpi.max(96);
    if logical >= 0 {
        ((i64::from(logical) * i64::from(d) + 48) / 96) as i32
    } else {
        -(((i64::from(-logical) * i64::from(d) + 48) / 96) as i32)
    }
}

/// 将整数 DPI 转为浮点缩放因子（至少 1.0）。
pub(crate) fn dpi_scale(dpi: i32) -> f32 {
    dpi.max(96) as f32 / 96.0
}

/// 查询指定窗口所在显示器的有效 DPI（至少 96）。
pub(crate) fn dpi_for_window(hwnd: HWND) -> i32 {
    if hwnd.is_invalid() {
        return 96;
    }
    // SAFETY: GetDpiForWindow 为只读查询，无效时返回 0。
    let d = unsafe { GetDpiForWindow(hwnd) } as i32;
    d.max(96)
}

/// 查询给定物理屏幕坐标所在显示器的有效 DPI（至少 96）。
pub(crate) fn dpi_for_point(x: i32, y: i32) -> i32 {
    let pt = POINT { x, y };
    // SAFETY: 仅查询最近显示器句柄及其有效 DPI。
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if mon.is_invalid() {
            return 96;
        }
        let mut dx = 96u32;
        let mut dy = 96u32;
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
            (dx as i32).max(96)
        } else {
            96
        }
    }
}

/// 查询给定物理屏幕坐标所在显示器的工作区（避开任务栏）；失败回退主屏工作区。
pub(crate) fn work_area_for_point(x: i32, y: i32) -> RECT {
    let pt = POINT { x, y };
    // SAFETY: 结构体已初始化 cbSize，仅执行只读查询。
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                return mi.rcWork;
            }
        }
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        work
    }
}

/// 使用线程本地缓存的系统字体执行回调；若系统缺少可用字体则返回 `None`。
pub(crate) fn with_ui_font<R>(f: impl FnOnce(&Font) -> R) -> Option<R> {
    UI_FONT
        .try_with(|cell| {
            let mut guard = cell.try_borrow_mut().ok()?;
            let font = guard.get_or_insert_with(|| Font::load_system().ok());
            font.as_ref().map(f)
        })
        .ok()
        .flatten()
}

/// 将预乘 RGBA `Frame` 拷贝进预分配的 32 位自上而下 BGRA DIB 并经 `UpdateLayeredWindow` 提交上屏。
///
/// # Safety
/// `mem_dc` 必须已选中与 `bits` 匹配的 DIB，且 `bits` 至少包含 `frame.width * frame.height * 4` 字节。
pub(crate) unsafe fn present_layered(
    hwnd: HWND,
    mem_dc: HDC,
    bits: *mut core::ffi::c_void,
    frame: &Frame,
    pos: Option<(i32, i32)>,
) -> io::Result<()> {
    let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "帧尺寸超出 Win32 范围",
        ));
    };
    let len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "帧字节数溢出"))?;
    if frame.rgba.len() != len || bits.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "帧缓冲与 DIB 尺寸不匹配",
        ));
    }
    // SAFETY: 由调用方保证 bits 指向足够大的可写 DIB 像素区。
    let dst = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, len) };
    frame.copy_as_bgra(dst);
    let size = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let dst_pt = pos.map(|(x, y)| POINT { x, y });
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: hwnd 与 mem_dc 在调用期间有效。
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            dst_pt.as_ref().map(|p| p as *const POINT),
            Some(&size),
            Some(mem_dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .map_err(to_io)
    }
}
