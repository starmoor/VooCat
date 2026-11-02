//! 全局输入钩子：低级鼠标与键盘。只统计活动量，不记键码也不记内容。
//! 回调跑在装钩子的线程上，必须立刻返回，慢了会拖住整个系统的输入。
//! 鼠标移动很密，这里只留最新的一处位置并保证收件箱里至多一张“有移动”的字条，由 `window::drain_inbox` 取走。

use std::{cell::Cell, io};

use whisker_core::perceive::MouseKind;
use whisker_platform::surface::UiEvent;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED,
    MSLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
};

use crate::to_io;

thread_local! {
    /// 最新一处鼠标位置。None 表示收件箱里没有待取的移动。
    static LATEST_MOVE: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

pub struct InputHooks {
    mouse: HHOOK,
    keyboard: Option<HHOOK>,
}

impl InputHooks {
    /// 装鼠标钩子。键盘钩子装不上不算失败，只是少了键盘活动量。
    pub fn install() -> io::Result<InputHooks> {
        // SAFETY: 钩子过程是本模块的静态函数，模块句柄在进程存活期间有效。
        unsafe {
            let instance = GetModuleHandleW(None).map_err(to_io)?;
            let module = Some(HINSTANCE(instance.0));
            let mouse =
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0).map_err(to_io)?;
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0).ok();
            Ok(InputHooks { mouse, keyboard })
        }
    }

    pub fn has_keyboard(&self) -> bool {
        self.keyboard.is_some()
    }
}

impl Drop for InputHooks {
    fn drop(&mut self) {
        // 钩子要在装它的线程上卸，本对象只在该线程上被丢弃。
        // SAFETY: 句柄由 install 得到并独占持有。
        unsafe {
            let _ = UnhookWindowsHookEx(self.mouse);
            if let Some(keyboard) = self.keyboard {
                let _ = UnhookWindowsHookEx(keyboard);
            }
        }
    }
}

/// 取走积压的鼠标移动。收件箱里的每张移动字条都要调一次它换成真实坐标。
pub fn take_move() -> Option<(i32, i32)> {
    LATEST_MOVE.try_with(Cell::take).ok().flatten()
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if code == HC_ACTION as i32 {
            // SAFETY: 低级鼠标钩子的 lParam 指向系统给的 MSLLHOOKSTRUCT，回调期间有效。
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            // 程序注入的事件不算用户活动，免得自动化脚本把猫逗得团团转。
            if info.flags & LLMHF_INJECTED == 0 {
                let kind = match wparam.0 as u32 {
                    // 侧键按下去也是一次点击，掉进下面的兜底会被当成轻轻一动。
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                        MouseKind::Click
                    }
                    WM_MOUSEWHEEL => MouseKind::Wheel,
                    _ => MouseKind::Move,
                };
                if kind == MouseKind::Move {
                    let fresh = LATEST_MOVE
                        .try_with(|slot| {
                            let fresh = slot.get().is_none();
                            slot.set(Some((info.pt.x, info.pt.y)));
                            fresh
                        })
                        .unwrap_or(false);
                    if fresh {
                        crate::window::push(UiEvent::Mouse { kind, x: 0, y: 0 });
                    }
                } else {
                    crate::window::push(UiEvent::Mouse {
                        kind,
                        x: info.pt.x,
                        y: info.pt.y,
                    });
                }
            }
        }
    }));
    // SAFETY: 必须把事件交还钩子链，不交还会吞掉用户的输入。
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if code == HC_ACTION as i32 {
            // SAFETY: 低级键盘钩子的 lParam 指向系统给的 KBDLLHOOKSTRUCT，回调期间有效。
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let injected = info.flags & LLKHF_INJECTED;
            if injected.0 == 0 {
                crate::window::push(UiEvent::Key);
            }
        }
    }));
    // SAFETY: 同上，必须交还钩子链。
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
