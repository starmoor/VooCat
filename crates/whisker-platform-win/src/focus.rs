//! 前台窗口：谁在前台、属于哪个进程、标题是什么。用 WinEvent 钩子等切换事件，不轮询。

use std::{
    cell::RefCell,
    collections::HashMap,
    io,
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
    EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, WINEVENT_OUTOFCONTEXT,
};
use windows::core::PWSTR;

use crate::window;

thread_local! {
    /// 进程 id 到可执行文件路径，连同记下它的滴答数。同一个进程的窗口会反复切换，别每次都开进程句柄。
    static PATHS: RefCell<HashMap<u32, (String, u64)>> = RefCell::new(HashMap::new());
}

/// 路径缓存的上限，超过就整表清空。
const PATH_CACHE_MAX: usize = 256;
/// 一条路径最多信这么久，毫秒。进程退出后系统会把它的 pid 发给新来的进程，
/// 一直信下去，那个新程序的窗口就全记在原来那个程序名下。过期重查，记错的时间有上限。
const PATH_CACHE_TTL_MS: u64 = 60_000;

pub struct ForegroundHook(HWINEVENTHOOK);

impl ForegroundHook {
    pub fn install() -> io::Result<ForegroundHook> {
        // SAFETY: 回调是本模块的静态函数；WINEVENT_OUTOFCONTEXT 表示回调在本线程的消息循环里跑。
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        Ok(ForegroundHook(hook))
    }
}

impl Drop for ForegroundHook {
    fn drop(&mut self) {
        // SAFETY: 句柄由 install 得到并独占持有。
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

unsafe extern "system" fn foreground_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    window::push(UiEvent::ForegroundChanged);
}

/// 当前前台窗口。没有前台窗口，前台是宠物窗口自己，或者读不到它属于哪个进程时返回 None。
pub fn foreground() -> Option<ForegroundInfo> {
    // SAFETY: 取前台窗口句柄并查它所属进程，都是只读查询。
    unsafe {
        let hwnd = GetForegroundWindow();
        // 弹菜单或聚焦自家开箱输入窗时，不是主人换了应用，按没有前台处理，不记入时长统计。
        if hwnd.is_invalid()
            || window::is_pet_window(hwnd)
            || crate::onboard_input::is_onboard_window(hwnd)
        {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        Some(ForegroundInfo {
            exe_path: process_path(pid)?,
            title: window_title(hwnd),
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
        String::from_utf16_lossy(&buf[..len as usize])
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

fn window_title(hwnd: HWND) -> String {
    // SAFETY: GetWindowTextW 对别的进程的窗口只读系统缓存的标题，不会向对方发消息而卡住。
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..copied])
    }
}

fn window_rect(hwnd: HWND) -> Option<Rect> {
    // SAFETY: GetWindowRect 只读窗口外框，不向目标进程发消息。
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        (w > 0 && h > 0).then(|| Rect::new(r.left, r.top, w, h))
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
