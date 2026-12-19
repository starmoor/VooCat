//! 前台窗口信息查询与带 TTL 缓存的进程可执行文件路径解析。

use std::{cell::RefCell, collections::HashMap};

use whisker_core::geom::Rect;
use whisker_platform::info::ForegroundInfo;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
};
use windows::core::PWSTR;

use crate::{rect_from_win32, window_text};

use super::is_own_window;

thread_local! {
    /// 进程 id 到可执行文件路径，连同记下它的滴答数。同一个进程的窗口会反复切换，别每次都开进程句柄。
    static PATHS: RefCell<HashMap<u32, (String, u64)>> = RefCell::new(HashMap::new());
}

/// 路径缓存的上限，超过就整表清空。
const PATH_CACHE_MAX: usize = 256;
/// 一条路径最多信这么久，毫秒。进程退出后系统会把它的 pid 发给新来的进程，
/// 一直信下去，那个新程序的窗口就全记在原来那个程序名下。过期重查，记错的时间有上限。
const PATH_CACHE_TTL_MS: u64 = 60_000;

/// 当前前台窗口。没有前台窗口，前台是宠物窗口自己，或者读不到它属于哪个进程时返回 None。
pub fn foreground() -> Option<ForegroundInfo> {
    // SAFETY: 取前台窗口句柄并查它所属进程，都是只读查询。
    unsafe {
        let hwnd = GetForegroundWindow();
        // 弹菜单或聚焦自家开箱输入窗/设置窗/调试窗时，不是主人换了应用，按没有前台处理，不记入时长统计。
        if hwnd.is_invalid() || is_own_window(hwnd) {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        Some(ForegroundInfo {
            exe_path: process_path(pid)?,
            title: window_text(hwnd),
            pid,
            rect: window_rect(hwnd),
        })
    }
}

/// 某个进程的可执行文件路径。查不到返回 None，比如系统进程没有权限。
pub(crate) fn process_path(pid: u32) -> Option<String> {
    // SAFETY: 只读系统滴答数。
    let now = unsafe { GetTickCount64() };
    let cached = PATHS.with(|cache| {
        cache
            .borrow()
            .get(&pid)
            .filter(|(_, at)| now.saturating_sub(*at) < PATH_CACHE_TTL_MS)
            .map(|(path, _)| path.clone())
    });
    if let Some(path) = cached {
        return Some(path);
    }
    // SAFETY: 进程句柄在本块内打开并关闭，缓冲区是本栈帧的。
    let path = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let queried = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        queried.ok()?;
        String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
    };
    PATHS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= PATH_CACHE_MAX {
            cache.clear();
        }
        cache.insert(pid, (path.clone(), now));
    });
    Some(path)
}

fn window_rect(hwnd: HWND) -> Option<Rect> {
    // SAFETY: GetWindowRect 只读窗口外框，不向目标进程发消息。
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let rect = rect_from_win32(r);
        (rect.w > 0 && rect.h > 0).then_some(rect)
    }
}
