//! 后台 MTA 线程的 UI Automation 密码框焦点检测。

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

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
