//! 线程本地高精度可等待定时器封装与帧间隔挂起辅助。

use std::cell::RefCell;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
};
use windows::core::PCWSTR;

/// 线程本地高精度可等待定时器：突破 Windows 默认 15.6ms 调度量化，让 16ms 帧间隔稳定跑到约 60fps。
struct HighResTimer(Option<HANDLE>);

impl Drop for HighResTimer {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            // SAFETY: 句柄由本结构体创建并独占持有。
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }
}

thread_local! {
    static FRAME_TIMER: RefCell<Option<HighResTimer>> = const { RefCell::new(None) };
}

/// 用高精度定时器挂起，若系统不支持则退回普通超时。
pub(super) unsafe fn wait_high_res(timeout_ms: u32) {
    if timeout_ms == 0 {
        return;
    }
    let handle = FRAME_TIMER
        .try_with(|slot| {
            let mut guard = slot.borrow_mut();
            let timer = guard.get_or_insert_with(|| {
                let h = unsafe {
                    CreateWaitableTimerExW(
                        None,
                        PCWSTR::null(),
                        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                        TIMER_ALL_ACCESS.0,
                    )
                }
                .ok();
                HighResTimer(h)
            });
            timer.0
        })
        .ok()
        .flatten();
    if let Some(handle) = handle {
        // 相对时间以 100 纳秒为单位取负；统一封顶 60 秒防止溢出与等待上限不一致。
        let clamped_ms = timeout_ms.min(60_000);
        let due_100ns = -i64::from(clamped_ms) * 10_000;
        // SAFETY: handle 为本线程有效的可等待定时器句柄。
        if unsafe { SetWaitableTimer(handle, &due_100ns, 0, None, None, false) }.is_ok() {
            let handles = [handle];
            unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(&handles),
                    clamped_ms.saturating_add(50),
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
            }
            return;
        }
    }
    // SAFETY: 回退路径没有等待对象，只睡到有消息或超时。
    unsafe {
        MsgWaitForMultipleObjectsEx(None, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}
