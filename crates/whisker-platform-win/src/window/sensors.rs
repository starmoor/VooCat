//! 宠物窗口全局输入钩子、前台窗口监听与会话通知的线程本地生命周期管理。

use std::{cell::RefCell, io};

use whisker_platform::info::SensorReport;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};

use super::LayeredWindow;

thread_local! {
    /// 卸载必须在装钩子的线程上，而窗口只在一个线程上用，所以放在线程本地，窗口销毁时取走。
    static SENSORS: RefCell<Option<Sensors>> = const { RefCell::new(None) };
}

struct Sensors {
    _input: crate::hooks::InputHooks,
    _foreground: Option<crate::focus::ForegroundHook>,
}

/// 在当前线程立即卸载已登记的全局钩子，避免窗口销毁后阻塞系统键鼠输入。
pub(super) fn clear_sensors() {
    let _ = SENSORS.try_with(|slot| {
        let _ = slot.try_borrow_mut().map(|mut g| g.take());
    });
}

impl LayeredWindow {
    /// 开始感知外界：全局鼠标键盘、前台窗口切换、会话与电源通知。
    /// 钩子装在本线程上，卸载也必须在同一线程，所以跟着窗口走，窗口销毁时卸掉。
    /// 鼠标钩子装不上就返回错误；键盘、前台、会话哪一项装不上只少那一项，在报告里说明。
    pub fn start_sensors(&mut self) -> io::Result<SensorReport> {
        let input = crate::hooks::InputHooks::install()?;
        let has_keyboard = input.has_keyboard();
        let foreground = crate::focus::ForegroundHook::install().ok();
        // SAFETY: hwnd 有效；登记后锁屏、解锁、远程连接与断开都会以消息送来。
        let session = if self.session_notified {
            true
        } else {
            let ok = unsafe { WTSRegisterSessionNotification(self.hwnd, NOTIFY_FOR_THIS_SESSION) }
                .is_ok();
            self.session_notified = ok;
            ok
        };
        let report = SensorReport {
            input: true,
            keyboard: has_keyboard,
            foreground: foreground.is_some(),
            session,
        };
        SENSORS.with(|slot| {
            *slot.borrow_mut() = Some(Sensors {
                _input: input,
                _foreground: foreground,
            });
        });
        Ok(report)
    }

    /// 重新装全局钩子。主循环卡过之后调，原因见 `Surface::rearm_sensors`。
    /// 先装新的再丢旧的，中间不留没有钩子的空档。
    pub fn rearm_sensors(&mut self) -> io::Result<()> {
        let input = crate::hooks::InputHooks::install()?;
        let foreground = crate::focus::ForegroundHook::install().ok();
        SENSORS.with(|slot| {
            *slot.borrow_mut() = Some(Sensors {
                _input: input,
                _foreground: foreground,
            });
        });
        Ok(())
    }
}
