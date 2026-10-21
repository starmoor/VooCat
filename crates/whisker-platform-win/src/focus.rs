//! 前台窗口与布局变化监测：用 WinEvent 钩子监听焦点切换、最小化、拖放结束与前台最大化/全屏变化，不轮询。

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io,
    mem::size_of,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use whisker_core::geom::Rect;
use whisker_platform::info::ForegroundInfo;
use whisker_platform::surface::UiEvent;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, HWINEVENTHOOK, IUIAutomation, SetWinEventHook, UnhookWinEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, GetForegroundWindow, GetWindowRect,
    GetWindowThreadProcessId, IsZoomed, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS,
};
use windows::core::PWSTR;

use crate::{rect_from_win32, window, window_text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ForegroundGeometry {
    hwnd: isize,
    zoomed: bool,
    covers_work: bool,
    covers_bounds: bool,
}

thread_local! {
    /// 进程 id 到可执行文件路径，连同记下它的滴答数。同一个进程的窗口会反复切换，别每次都开进程句柄。
    static PATHS: RefCell<HashMap<u32, (String, u64)>> = RefCell::new(HashMap::new());
    /// 最近一次见到的前台窗口最大化/铺满状态，用于门控高频 `EVENT_OBJECT_LOCATIONCHANGE`。
    static LAST_FG_GEOM: Cell<Option<ForegroundGeometry>> = const { Cell::new(None) };
}

/// 路径缓存的上限，超过就整表清空。
const PATH_CACHE_MAX: usize = 256;
/// 一条路径最多信这么久，毫秒。进程退出后系统会把它的 pid 发给新来的进程，
/// 一直信下去，那个新程序的窗口就全记在原来那个程序名下。过期重查，记错的时间有上限。
const PATH_CACHE_TTL_MS: u64 = 60_000;

pub struct ForegroundHook(Vec<HWINEVENTHOOK>);

impl ForegroundHook {
    pub fn install() -> io::Result<ForegroundHook> {
        let specs = [
            // 前台切换不跳过本进程，确保切回自家设置/调试窗时能立刻清掉外部前台状态。
            (
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                WINEVENT_OUTOFCONTEXT,
            ),
            (
                EVENT_SYSTEM_MINIMIZESTART,
                EVENT_SYSTEM_MINIMIZEEND,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ),
            (
                EVENT_SYSTEM_MOVESIZEEND,
                EVENT_SYSTEM_MOVESIZEEND,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ),
            (
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ),
        ];
        let mut guard = ForegroundHook(Vec::with_capacity(specs.len()));
        for (min, max, flags) in specs {
            // SAFETY: 回调是本模块的静态函数；WINEVENT_OUTOFCONTEXT 表示回调在本线程的消息循环里跑。
            let hook =
                unsafe { SetWinEventHook(min, max, None, Some(win_event_proc), 0, 0, flags) };
            if hook.is_invalid() {
                // `guard` 在此处 drop，自动逐一 `UnhookWinEvent` 释放所有先前已注册句柄。
                return Err(io::Error::last_os_error());
            }
            guard.0.push(hook);
        }
        // SAFETY: 只读当前前台窗口状态，初始化门控基线。
        let init_geom = unsafe { probe_foreground_geometry(GetForegroundWindow()) };
        let _ = LAST_FG_GEOM.try_with(|c| c.set(init_geom));
        Ok(guard)
    }
}

impl Drop for ForegroundHook {
    fn drop(&mut self) {
        // SAFETY: 所有句柄均由 `install` 得到并独占持有。
        for hook in self.0.drain(..) {
            if !hook.is_invalid() {
                unsafe {
                    let _ = UnhookWinEvent(hook);
                }
            }
        }
    }
}

fn is_own_window(hwnd: HWND) -> bool {
    window::is_pet_window(hwnd)
        || crate::ui::menu::is_menu_window(hwnd)
        || crate::onboard_input::is_onboard_window(hwnd)
        || crate::settings_dialog::is_settings_window(hwnd)
        || crate::debug_window::is_debug_window(hwnd)
        || crate::chat_input::is_chat_window(hwnd)
}

fn rect_covers(outer: RECT, inner: RECT) -> bool {
    let w = inner.right.saturating_sub(inner.left);
    let h = inner.bottom.saturating_sub(inner.top);
    w > 0
        && h > 0
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

unsafe fn probe_foreground_geometry(hwnd: HWND) -> Option<ForegroundGeometry> {
    if hwnd.is_invalid() || is_own_window(hwnd) {
        return None;
    }
    // SAFETY: 全部为只读窗口与显示器几何查询，不向目标进程发消息。
    unsafe {
        let zoomed = IsZoomed(hwnd).as_bool();
        let mut wr = RECT::default();
        let (covers_work, covers_bounds) = if GetWindowRect(hwnd, &mut wr).is_ok() {
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !mon.is_invalid() && GetMonitorInfoW(mon, &mut mi).as_bool() {
                (rect_covers(wr, mi.rcWork), rect_covers(wr, mi.rcMonitor))
            } else {
                (false, false)
            }
        } else {
            (false, false)
        };
        Some(ForegroundGeometry {
            hwnd: hwnd.0 as isize,
            zoomed,
            covers_work,
            covers_bounds,
        })
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    let _ = std::panic::catch_unwind(|| unsafe { handle_win_event(event, hwnd, object, child) });
}

unsafe fn handle_win_event(event: u32, hwnd: HWND, object: i32, child: i32) {
    match event {
        EVENT_SYSTEM_FOREGROUND => {
            let geom = unsafe { probe_foreground_geometry(GetForegroundWindow()) };
            let _ = LAST_FG_GEOM.try_with(|c| c.set(geom));
            window::push(UiEvent::ForegroundChanged);
        }
        EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND | EVENT_SYSTEM_MOVESIZEEND => {
            if object != OBJID_WINDOW.0
                || child != CHILDID_SELF as i32
                || hwnd.is_invalid()
                || is_own_window(hwnd)
            {
                return;
            }
            let geom = unsafe { probe_foreground_geometry(GetForegroundWindow()) };
            let _ = LAST_FG_GEOM.try_with(|c| c.set(geom));
            window::push(UiEvent::ForegroundChanged);
        }
        EVENT_OBJECT_LOCATIONCHANGE => {
            if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || hwnd.is_invalid() {
                return;
            }
            let fg = unsafe { GetForegroundWindow() };
            if fg.is_invalid() || hwnd != fg || is_own_window(hwnd) {
                return;
            }
            let next = unsafe { probe_foreground_geometry(hwnd) };
            let changed = LAST_FG_GEOM
                .try_with(|c| c.replace(next) != next)
                .unwrap_or(false);
            if changed {
                window::push(UiEvent::ForegroundChanged);
            }
        }
        _ => {}
    }
}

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

/// UI Automation 查询失败后的重连冷却，避免反复初始化 COM。
const UIA_RETRY_COOLDOWN: Duration = Duration::from_secs(5);

struct UiaWorker {
    wake: SyncSender<()>,
    last: Arc<AtomicBool>,
}

static UIA_WORKER: OnceLock<Option<UiaWorker>> = OnceLock::new();

/// 查询当前获得焦点的控件是否为密码框。
/// UIA 是跨进程同步 COM 调用，不能在 UI 主线程上直接调（会阻塞消息循环并可能触发低级钩子超时或重入）。
/// 这里只唤醒后台 MTA 线程刷新并立刻返回最近一次结果；只读控件 `IsPassword` 布尔属性，不读内容。
pub fn focused_is_password() -> bool {
    let Some(worker) = UIA_WORKER.get_or_init(spawn_uia_worker) else {
        return false;
    };
    let _ = worker.wake.try_send(());
    worker.last.load(Ordering::Relaxed)
}

fn spawn_uia_worker() -> Option<UiaWorker> {
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    let last = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&last);
    let spawned = thread::Builder::new()
        .name("voocat-uia".into())
        .spawn(move || uia_loop(rx, flag));
    match spawned {
        Ok(_) => Some(UiaWorker { wake: tx, last }),
        Err(_) => None,
    }
}

fn uia_loop(rx: mpsc::Receiver<()>, last: Arc<AtomicBool>) {
    // SAFETY: 专用后台线程按 MTA 初始化 COM，退出前先释放 COM 接口再配对 CoUninitialize。
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let mut uia: Option<IUIAutomation> = None;
    let mut next_retry = Instant::now();

    while rx.recv().is_ok() {
        while rx.try_recv().is_ok() {}
        if uia.is_none() && Instant::now() >= next_retry {
            // SAFETY: 当前线程已初始化 MTA COM，只创建只读的 CUIAutomation 实例。
            uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
            if uia.is_none() {
                next_retry = Instant::now() + UIA_RETRY_COOLDOWN;
            }
        }
        let is_pwd = match uia.as_ref() {
            Some(client) => query_password_flag(client),
            None => false,
        };
        last.store(is_pwd, Ordering::Relaxed);
    }

    drop(uia);
    if com_ok {
        // SAFETY: 与本线程成功的 CoInitializeEx 一一配对，且所有 COM 接口已先释放。
        unsafe { CoUninitialize() };
    }
}

fn query_password_flag(uia: &IUIAutomation) -> bool {
    // SAFETY: uia 是在当前 MTA 线程合法创建的 COM 接口；只读焦点控件的布尔属性 IsPassword，
    // 绝不读取控件文本或值模式。
    unsafe {
        let Ok(element) = uia.GetFocusedElement() else {
            return false;
        };
        element
            .CurrentIsPassword()
            .map(|flag| flag.as_bool())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_covers_checks_full_containment_and_non_empty_inner() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let exact = work;
        let larger = RECT {
            left: -8,
            top: -8,
            right: 1928,
            bottom: 1048,
        };
        let partial = RECT {
            left: 100,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let empty = RECT::default();
        assert!(rect_covers(exact, work));
        assert!(rect_covers(larger, work));
        assert!(!rect_covers(partial, work));
        assert!(!rect_covers(larger, empty));
    }
}
