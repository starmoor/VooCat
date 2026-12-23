//! 可见顶层窗口的显式 Z 序快照与单窗瞬时状态查询，供单向平台地形、遮挡减法与快通道随窗跟踪使用。
//! 入口先确保 Per-Monitor V2 DPI 感知；矩形优先取 `DWMWA_EXTENDED_FRAME_BOUNDS`，失败或为空回退 `GetWindowRect`。

use std::collections::HashSet;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use whisker_core::geom::Rect;
use whisker_platform::info::{RawWindow, TrackedWindow};
use windows::Win32::Foundation::{
    ERROR_INVALID_WINDOW_HANDLE, ERROR_SUCCESS, HWND, RECT, SetLastError,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDNEXT, GWL_EXSTYLE, GetShellWindow, GetTopWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW,
};

use crate::{focus, rect_from_win32, to_io, window, window_text};

/// 单次 Z 序遍历硬上限，防止并发重排形成异常环或超长阻塞。
const MAX_TRAVERSE_STEPS: usize = 2048;
/// 遍历期间遇到瞬态句柄失效或并发重排成环时的最大重试次数（含首次）。
const MAX_VISIBLE_ATTEMPTS: usize = 3;

static DPI_READY: AtomicBool = AtomicBool::new(false);

fn ensure_dpi() {
    if !DPI_READY.load(Ordering::Acquire) && window::init_dpi().is_ok() {
        DPI_READY.store(true, Ordering::Release);
    }
}

/// 按显式 Z 序自顶向下枚举当前桌面上看得见、有标题、非工具且非本进程的顶层窗口。
/// 若遍历中因并发销毁、成环或超出 `MAX_TRAVERSE_STEPS` 失败，返回 `Err` 让调用方沿用上一张快照，绝不交回残缺列表。
pub fn visible() -> io::Result<Vec<RawWindow>> {
    ensure_dpi();
    let mut last_err = None;
    for _ in 0..MAX_VISIBLE_ATTEMPTS {
        match visible_once() {
            Ok(list) => return Ok(list),
            Err(TraverseErr::Transient(e)) => last_err = Some(e),
            Err(TraverseErr::Fatal(e)) => return Err(e),
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("枚举可见窗口重试耗尽")))
}

enum TraverseErr {
    Transient(io::Error),
    Fatal(io::Error),
}

fn visible_once() -> Result<Vec<RawWindow>, TraverseErr> {
    let self_pid = std::process::id();
    // SAFETY: 只读查询桌面壳窗口与顶层窗口链；遇到句柄失效/异常直接返回 Err。
    let shell = unsafe { GetShellWindow() };
    let mut cur =
        unsafe { finish_hwnd_query(|| GetTopWindow(None)) }.map_err(TraverseErr::Fatal)?;
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    let mut steps = 0usize;

    while let Some(hwnd) = cur {
        if steps >= MAX_TRAVERSE_STEPS {
            return Err(TraverseErr::Fatal(io::Error::other(
                "顶层窗口 Z 序遍历超过上限，放弃残缺快照",
            )));
        }
        if !visited.insert(hwnd.0 as usize) {
            return Err(TraverseErr::Transient(io::Error::other(
                "顶层窗口 Z 序遍历检测到重复句柄",
            )));
        }
        steps += 1;
        // 先取下一句柄再读属性，降低当前窗口在读取瞬间销毁的概率。
        let next = unsafe { finish_hwnd_query(|| GetWindow(hwnd, GW_HWNDNEXT)) }.map_err(|e| {
            if is_invalid_hwnd(&e) {
                TraverseErr::Transient(e)
            } else {
                TraverseErr::Fatal(e)
            }
        })?;
        if let Some(item) = unsafe { inspect_window(hwnd, shell, self_pid) }? {
            out.push(item);
        }
        cur = next;
    }
    Ok(out)
}

fn is_invalid_hwnd(e: &io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_INVALID_WINDOW_HANDLE.0 as i32)
        || e.raw_os_error() == Some(ERROR_INVALID_WINDOW_HANDLE.to_hresult().0)
}

/// 按句柄整数查询单个窗口的瞬时几何与可见态，供 100ms 快通道随窗跟踪使用。
pub fn window_rect(id: u64) -> io::Result<Option<TrackedWindow>> {
    ensure_dpi();
    if id == 0 || id > usize::MAX as u64 {
        return Ok(None);
    }
    let hwnd = HWND(id as usize as *mut core::ffi::c_void);
    // SAFETY: 先通过 `IsWindow` 校验句柄有效，所有调用均为只读窗口属性查询。
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Ok(None);
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if tid == 0 || pid == 0 {
            return Ok(None);
        }
        let visible = IsWindowVisible(hwnd).as_bool();
        let minimized = IsIconic(hwnd).as_bool();
        let cloaked = is_cloaked(hwnd);
        let rect = match visible_rect(hwnd) {
            Ok(r) => r,
            Err(_) if !IsWindow(Some(hwnd)).as_bool() => return Ok(None),
            // 窗口已不可见/最小化/被隐藏时，即使矩形暂不可读也保留真实可见态，避免延误失撑判定。
            Err(_) if !visible || minimized || cloaked => Rect::default(),
            Err(e) => return Err(e),
        };
        Ok(Some(TrackedWindow {
            id,
            pid,
            rect,
            visible,
            minimized,
            cloaked,
        }))
    }
}

/// 调用 `GetTopWindow` / `GetWindow` 前先清零线程错误码，把空桌面/链尾的 `ERROR_SUCCESS` 统一转为 `Ok(None)`。
unsafe fn finish_hwnd_query<F>(call: F) -> io::Result<Option<HWND>>
where
    F: FnOnce() -> windows::core::Result<HWND>,
{
    unsafe { SetLastError(ERROR_SUCCESS) };
    match call() {
        Ok(hwnd) if !hwnd.is_invalid() => Ok(Some(hwnd)),
        Ok(_) => Ok(None),
        Err(e) if e.code() == ERROR_SUCCESS.to_hresult() => Ok(None),
        Err(e) => Err(to_io(e)),
    }
}

unsafe fn inspect_window(
    hwnd: HWND,
    shell: HWND,
    self_pid: u32,
) -> Result<Option<RawWindow>, TraverseErr> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || window::is_pet_window(hwnd)
            || hwnd == shell
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            || is_cloaked(hwnd)
        {
            return Ok(None);
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // 强制排除本进程窗口（如 `settings_dialog.rs` 不带 `WS_EX_TOOLWINDOW`）。
        if tid == 0 || pid == 0 || pid == self_pid {
            return Ok(None);
        }
        let rect = match visible_rect(hwnd) {
            Ok(r) => r,
            Err(_) if !IsWindow(Some(hwnd)).as_bool() => return Ok(None),
            Err(e) => return Err(TraverseErr::Transient(e)),
        };
        if rect.w <= 0 || rect.h <= 0 {
            return Ok(None);
        }
        let title = window_text(hwnd);
        if title.is_empty() {
            return Ok(None);
        }
        Ok(Some(RawWindow {
            id: hwnd.0 as usize as u64,
            rect,
            title,
            exe_path: focus::process_path(pid).unwrap_or_default(),
            pid,
            // 最小化的窗口矩形一般落在屏幕外，位置不可信，未实测。认这个标记，别认矩形。
            minimized: IsIconic(hwnd).as_bool(),
        }))
    }
}

/// 优先读取 DWM 去除透明阴影后的非空可见外框，失败或返回空矩形时回退 `GetWindowRect`。
unsafe fn visible_rect(hwnd: HWND) -> io::Result<Rect> {
    let mut raw = RECT::default();
    let size = std::mem::size_of::<RECT>() as u32;
    unsafe {
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut raw as *mut RECT).cast(),
            size,
        )
        .is_ok()
        {
            let rect = rect_from_win32(raw);
            if rect.w > 0 && rect.h > 0 {
                return Ok(rect);
            }
        }
        GetWindowRect(hwnd, &mut raw).map_err(to_io)?;
        Ok(rect_from_win32(raw))
    }
}

/// 被 DWM 隐藏的窗口，比如最小化到别处的 UWP 应用，看得见的名册里不该有它（Win7 无该属性，直接返回 `false`）。
unsafe fn is_cloaked(hwnd: HWND) -> bool {
    if !crate::compat::supports_window_cloaking() {
        return false;
    }
    let mut cloaked = 0u32;
    let size = std::mem::size_of::<u32>() as u32;
    // SAFETY: 只读属性，缓冲区是本栈帧的四个字节。
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), size) }
        .is_ok()
        && cloaked != 0
}
