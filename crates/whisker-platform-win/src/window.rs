//! 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。
//! 消息泵也在这里：窗口消息翻成 UiEvent 放进线程本地收件箱，主循环按需取走。

use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    ptr::null_mut,
};

use whisker_core::geom::{Point, Rect};
use whisker_platform::{
    info::{SensorReport, SessionEvent},
    surface::{Surface, UiEvent},
};
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_ACCESS_DENIED, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HANDLE,
    HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

const CLASS_NAME: &str = "VooCatPetWindow";
/// 让 PrintWindow 连 DWM 合成后的内容一起交出来。
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

const TRAY_TIP: &str = "VooCat";

thread_local! {
    static INBOX: RefCell<Vec<UiEvent>> = const { RefCell::new(Vec::new()) };
    static QUIT: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
    static TRAY: RefCell<Option<crate::tray::TrayIcon>> = const { RefCell::new(None) };
}

pub(crate) fn push(event: UiEvent) {
    // 主循环只在不派发消息时取事件，这里的借用不会撞上。真撞上了就丢事件，不让 panic 穿过 FFI。
    let _ = INBOX.try_with(|inbox| inbox.try_borrow_mut().map(|mut inbox| inbox.push(event)));
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = lparam.0 as u16 as i16 as i32;
    let y = (lparam.0 >> 16) as u16 as i16 as i32;
    let taskbar_msg = TASKBAR_CREATED_MSG.try_with(Cell::get).unwrap_or(0);
    if taskbar_msg != 0 && msg == taskbar_msg {
        let _ = TRAY.try_with(|slot| {
            if let Ok(guard) = slot.try_borrow()
                && let Some(tray) = guard.as_ref()
            {
                tray.readd(TRAY_TIP);
            }
        });
        return LRESULT(0);
    }
    match msg {
        WM_MOUSEMOVE => push(UiEvent::Cursor { x, y }),
        // 类带 CS_DBLCLKS，双击的第二下按下来的是 DBLCLK 不是 DOWN。不接住它，这一下就拖不动。
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => push(UiEvent::LeftDown { x, y }),
        WM_LBUTTONUP => push(UiEvent::LeftUp { x, y }),
        WM_RBUTTONUP => push(UiEvent::RightUp { x, y }),
        crate::tray::WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_RBUTTONUP => push(UiEvent::TrayMenu),
                WM_LBUTTONDBLCLK => push(UiEvent::OpenSettings),
                _ => {}
            }
        }
        WM_CLOSE => push(UiEvent::Close),
        WM_WTSSESSION_CHANGE => {
            let what = match wparam.0 as u32 {
                WTS_SESSION_LOCK => Some(SessionEvent::Lock),
                WTS_SESSION_UNLOCK => Some(SessionEvent::Unlock),
                WTS_REMOTE_CONNECT => Some(SessionEvent::RemoteConnect),
                WTS_REMOTE_DISCONNECT => Some(SessionEvent::RemoteDisconnect),
                _ => None,
            };
            if let Some(what) = what {
                push(UiEvent::Lifecycle(what));
            }
        }
        WM_POWERBROADCAST => {
            let what = match wparam.0 as u32 {
                PBT_APMSUSPEND => Some(SessionEvent::Suspend),
                // 每次唤醒都先来一条 RESUMEAUTOMATIC，是人把电脑叫醒时还会再跟一条 RESUMESUSPEND。
                // 只认前一条，一次唤醒只报一次，否则内核会连发两次 Resume。
                PBT_APMRESUMEAUTOMATIC => Some(SessionEvent::Resume),
                _ => None,
            };
            if let Some(what) = what {
                push(UiEvent::Lifecycle(what));
            }
            // 文档要求处理过这条消息就回 TRUE。允许睡眠的询问消息 Vista 起不再发，回 TRUE 不拦也不放。
            return LRESULT(1);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(UiEvent::DisplayChanged),
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => {
            push(UiEvent::DisplayChanged);
        }
        WM_DESTROY => QUIT.with(|q| q.set(true)),
        WM_ERASEBKGND => return LRESULT(1),
        _ => {
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
    }
    LRESULT(0)
}

/// 进程级 DPI 感知。必须在建任何窗口之前调一次；已经设过时会被拒，那不算错，沿用现值。
pub fn init_dpi() -> io::Result<()> {
    match unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        Ok(()) => Ok(()),
        Err(e) if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) => Ok(()),
        Err(e) => Err(to_io(e)),
    }
}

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
unsafe fn wait_high_res(timeout_ms: u32) {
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

/// 等消息或超时，把积压的消息全部派发掉。返回 false 表示窗口已销毁，主循环该退出。
pub fn pump(timeout_ms: u32) -> bool {
    // SAFETY: 仅在创建窗口的 UI 线程上泵消息。
    unsafe {
        wait_high_res(timeout_ms);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if crate::onboard_input::is_dialog_message(&mut msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    !QUIT.with(Cell::get)
}

thread_local! {
    /// 宠物窗口自己的句柄，按整数存。枚举桌面窗口时靠它把自己排除。
    static PET_HWND: Cell<isize> = const { Cell::new(0) };
    /// 卸载必须在装钩子的线程上，而窗口只在一个线程上用，所以放在线程本地，窗口销毁时取走。
    static SENSORS: RefCell<Option<Sensors>> = const { RefCell::new(None) };
}

struct Sensors {
    _input: crate::hooks::InputHooks,
    _foreground: Option<crate::focus::ForegroundHook>,
}

pub(crate) fn is_pet_window(hwnd: HWND) -> bool {
    PET_HWND.with(|slot| slot.get() != 0 && slot.get() == hwnd.0 as isize)
}

/// 取走积压的窗口事件并清空收件箱。只能在主循环里、不派发消息时调。
/// 鼠标移动在钩子里只留了最新位置，这里换成真实坐标。
pub fn drain_inbox() -> Vec<UiEvent> {
    INBOX
        .with(|inbox| std::mem::take(&mut *inbox.borrow_mut()))
        .into_iter()
        .map(|event| match event {
            UiEvent::Mouse {
                kind: whisker_core::perceive::MouseKind::Move,
                ..
            } => {
                let (x, y) = crate::hooks::take_move().unwrap_or((0, 0));
                UiEvent::Mouse {
                    kind: whisker_core::perceive::MouseKind::Move,
                    x,
                    y,
                }
            }
            other => other,
        })
        .collect()
}

pub struct LayeredWindow {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    /// DIB 像素区起点，布局是自上而下的预乘 BGRA。
    bits: *mut core::ffi::c_void,
    width: i32,
    height: i32,
    click_through: bool,
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        // 释放实时调试窗口（如果曾打开过）。
        crate::debug_window::destroy();
        crate::onboard_input::destroy();
        // 先卸掉系统托盘图标，避免窗口销毁后托盘留下幽灵图标。
        let _ = TRAY.try_with(|slot| slot.borrow_mut().take());
        // SAFETY: 这些句柄都由本对象创建并独占持有。
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = DestroyWindow(self.hwnd);
            self.destroy_dib();
        }
        // 窗口没了，主线程就不再派发消息，可低级钩子要等这条线程回话。
        // 多留一刻，全系统的键鼠输入就跟着卡一刻，所以当场卸掉，不等线程结束。
        let _ = SENSORS.try_with(|slot| slot.borrow_mut().take());
        if is_pet_window(self.hwnd) {
            // 句柄值会被系统回收再用，留着旧值会把别人的窗口当成自己。
            PET_HWND.with(|slot| slot.set(0));
        }
    }
}

impl LayeredWindow {
    /// 建窗并显示。位置与尺寸都是物理像素。
    pub fn create(x: i32, y: i32, width: i32, height: i32) -> io::Result<LayeredWindow> {
        QUIT.with(|q| q.set(false));
        let class = to_wide(CLASS_NAME);
        // SAFETY: 类名在本函数期间活着，窗口与 GDI 资源出错的分支里都已释放。
        unsafe {
            let instance = GetModuleHandleW(None).map_err(to_io)?;
            register_class(&class, instance)?;
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                x,
                y,
                width.max(1),
                height.max(1),
                None,
                None,
                Some(windows::Win32::Foundation::HINSTANCE(instance.0)),
                None,
            )
            .map_err(to_io)?;
            let dib = match create_dib(width.max(1), height.max(1)) {
                Ok(dib) => dib,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            PET_HWND.with(|slot| slot.set(hwnd.0 as isize));
            let taskbar_name = to_wide("TaskbarCreated");
            let taskbar_id = RegisterWindowMessageW(PCWSTR(taskbar_name.as_ptr()));
            TASKBAR_CREATED_MSG.with(|slot| slot.set(taskbar_id));
            if let Ok(tray) = crate::tray::TrayIcon::add(hwnd, TRAY_TIP) {
                TRAY.with(|slot| *slot.borrow_mut() = Some(tray));
            }
            Ok(LayeredWindow {
                hwnd,
                mem_dc: dib.0,
                bitmap: dib.1,
                old_bitmap: dib.2,
                bits: dib.3,
                width: width.max(1),
                height: height.max(1),
                click_through: false,
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// 开始感知外界：全局鼠标键盘、前台窗口切换、会话与电源通知。
    /// 钩子装在本线程上，卸载也必须在同一线程，所以跟着窗口走，窗口销毁时卸掉。
    /// 鼠标钩子装不上就返回错误；键盘、前台、会话哪一项装不上只少那一项，在报告里说明。
    pub fn start_sensors(&mut self) -> io::Result<SensorReport> {
        let input = crate::hooks::InputHooks::install()?;
        let has_keyboard = input.has_keyboard();
        let foreground = crate::focus::ForegroundHook::install().ok();
        // SAFETY: hwnd 有效；登记后锁屏、解锁、远程连接与断开都会以消息送来。
        let session =
            unsafe { WTSRegisterSessionNotification(self.hwnd, NOTIFY_FOR_THIS_SESSION) }.is_ok();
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

    /// 抓窗口在屏幕上合成后的样子，用来验证上屏结果。不依赖显示设备，RDP 断开的会话里也能用。
    pub fn snapshot(&self) -> io::Result<whisker_render::frame::Frame> {
        let rect = self.rect()?;
        // SAFETY: 取整屏 DC 只为拿色深，用完立刻归还。
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            let frame = crate::capture::with_bitmap(screen, rect.w, rect.h, |mem, _bitmap| {
                // SAFETY: hwnd 与 mem 都有效。
                if !PrintWindow(self.hwnd, mem, PW_RENDERFULLCONTENT).as_bool() {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
            ReleaseDC(None, screen);
            frame
        }
    }

    /// 窗口在虚拟屏幕上的矩形。
    pub fn rect(&self) -> io::Result<Rect> {
        let mut r = RECT::default();
        // SAFETY: r 是本栈帧上的可写内存。
        unsafe { GetWindowRect(self.hwnd, &mut r) }.map_err(to_io)?;
        Ok(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    /// 所在显示器的缩放，96 DPI 为 1.0。
    pub fn dpi_scale(&self) -> f32 {
        // SAFETY: hwnd 有效。
        (unsafe { GetDpiForWindow(self.hwnd) }.max(96)) as f32 / 96.0
    }

    /// 把一帧画上屏。帧的尺寸与窗口不同时会先改窗口尺寸。
    pub fn present(&mut self, frame: &Frame) -> io::Result<()> {
        let (w, h) = (frame.width as i32, frame.height as i32);
        if w != self.width || h != self.height {
            self.resize(w, h)?;
        }
        let len = self.width as usize * self.height as usize * 4;
        // SAFETY: bits 指向 DIB 像素区，create_dib 按同样的尺寸分配。
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u8, len) };
        frame.copy_as_bgra(dst);
        // SAFETY: mem_dc 里选中的正是 bits 所属的 DIB。
        unsafe {
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                self.hwnd,
                None,
                None,
                Some(&size),
                Some(self.mem_dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .map_err(to_io)
        }
    }

    pub fn move_to(&mut self, x: i32, y: i32) -> io::Result<()> {
        // SAFETY: hwnd 有效。
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .map_err(to_io)
        }
    }

    /// 打开后鼠标事件直接落到下层窗口；猫身上不透明的像素处由内核决定关掉它。
    pub fn set_click_through(&mut self, on: bool) -> io::Result<()> {
        if on == self.click_through {
            return Ok(());
        }
        // SAFETY: hwnd 有效。改了扩展样式要带 SWP_FRAMECHANGED 再调一次 SetWindowPos 才生效。
        unsafe {
            let current = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            // 扩展样式至少带着分层与置顶，读到 0 只可能是失败。不挡的话会把其余样式一并抹掉。
            if current == 0 {
                return Err(io::Error::last_os_error());
            }
            let style = WINDOW_EX_STYLE(current as u32);
            let style = if on {
                style | WS_EX_TRANSPARENT
            } else {
                style & !WS_EX_TRANSPARENT
            };
            // 返回值是改动前的样式，同样不会是 0。失败时不更新缓存，内核下次还会再发。
            if SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style.0 as isize) == 0 {
                return Err(io::Error::last_os_error());
            }
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOZORDER
                    | SWP_NOACTIVATE
                    | SWP_FRAMECHANGED
                    | SWP_NOOWNERZORDER,
            )
            .map_err(to_io)?;
        }
        self.click_through = on;
        Ok(())
    }

    /// 拖动期间抓住鼠标，光标滑出窗口也收得到松开事件。
    pub fn capture_mouse(&self, on: bool) {
        // SAFETY: hwnd 有效。
        unsafe {
            if on {
                SetCapture(self.hwnd);
            } else {
                let _ = ReleaseCapture();
            }
        }
    }

    /// 在光标处弹出菜单，返回选中项的下标，没选返回 None。调用期间自己跑模态循环。
    pub fn popup_menu(&self, items: &[&str]) -> io::Result<Option<usize>> {
        // SAFETY: 菜单句柄在本函数内创建并销毁。
        unsafe {
            let menu = CreatePopupMenu().map_err(to_io)?;
            let mut built = Ok(());
            for (i, item) in items.iter().enumerate() {
                let text = to_wide(item);
                if let Err(e) = AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(text.as_ptr())) {
                    built = Err(to_io(e));
                    break;
                }
            }
            let previous = GetForegroundWindow();
            let picked = if built.is_ok() {
                let mut cursor = POINT::default();
                let _ = GetCursorPos(&mut cursor);
                // 窗口平时不抢焦点，菜单因此不会在点别处时自动关掉。先把自己提到前台，关掉后补一条空消息归还。
                let _ = SetForegroundWindow(self.hwnd);
                TrackPopupMenuEx(
                    menu,
                    (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN).0,
                    cursor.x,
                    cursor.y,
                    self.hwnd,
                    None,
                )
            } else {
                windows::core::BOOL(0)
            };
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            // 窗口平时不抢焦点。菜单把它提到了前台，关掉后键盘会落到猫身上，所以把前台还给之前那个窗口。
            if !previous.is_invalid() && previous != self.hwnd && GetForegroundWindow() == self.hwnd
            {
                let _ = SetForegroundWindow(previous);
            }
            let _ = DestroyMenu(menu);
            built?;
            // TPM_RETURNCMD 让返回值是菜单项 id，我们用下标加一当 id，0 表示取消或出错。
            // 负数不可能是 id，不挡的话 as usize 会回绕成一个假下标。
            if picked.0 < 0 {
                return Err(io::Error::other("弹出菜单失败"));
            }
            Ok((picked.0 as usize).checked_sub(1))
        }
    }

    fn resize(&mut self, width: i32, height: i32) -> io::Result<()> {
        let dib = create_dib(width, height)?;
        // SAFETY: 旧 DIB 由本对象独占持有。
        self.destroy_dib();
        self.mem_dc = dib.0;
        self.bitmap = dib.1;
        self.old_bitmap = dib.2;
        self.bits = dib.3;
        self.width = width;
        self.height = height;
        // SAFETY: hwnd 有效。
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                width,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .map_err(to_io)
        }
    }

    /// 调用方保证此刻没有窗口消息在本线程派发。
    fn destroy_dib(&mut self) {
        // SAFETY: 这些 GDI 句柄由本对象独占持有，且只在本线程使用。
        unsafe {
            if !self.mem_dc.is_invalid() {
                SelectObject(self.mem_dc, self.old_bitmap);
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
            self.mem_dc = HDC::default();
            self.bitmap = HBITMAP::default();
            self.old_bitmap = HGDIOBJ::default();
            self.bits = null_mut();
        }
    }
}

/// 类只需要注册一次。重复注册返回的错误是“类已存在”，那不算失败。
fn register_class(class: &[u16], instance: windows::Win32::Foundation::HMODULE) -> io::Result<()> {
    // SAFETY: class 与 instance 在调用期间有效。
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: windows::Win32::Foundation::HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc) != 0 {
            return Ok(());
        }
        let err = GetLastError();
        if err == ERROR_CLASS_ALREADY_EXISTS {
            Ok(())
        } else {
            Err(to_io(windows::core::Error::from(err)))
        }
    }
}

fn create_dib(
    width: i32,
    height: i32,
) -> io::Result<(HDC, HBITMAP, HGDIOBJ, *mut core::ffi::c_void)> {
    // SAFETY: 每个 GDI 资源在出错分支里都成对释放。
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        let mem_dc = CreateCompatibleDC(Some(screen));
        if mem_dc.is_invalid() {
            // 先取错误码再还 DC，免得 ReleaseDC 把它冲掉。
            let err = io::Error::last_os_error();
            ReleaseDC(None, screen);
            return Err(err);
        }
        ReleaseDC(None, screen);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        // 负高度表示像素自上而下存放，和 Frame 一致。
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bitmap = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            Ok(bitmap) => bitmap,
            Err(e) => {
                let _ = DeleteDC(mem_dc);
                return Err(to_io(e));
            }
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(mem_dc);
            return Err(io::Error::other("CreateDIBSection 没给出像素地址"));
        }
        let old = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
        Ok((mem_dc, bitmap, old, bits))
    }
}

impl Surface for LayeredWindow {
    fn pump(&mut self, timeout_ms: u32) -> bool {
        pump(timeout_ms)
    }

    fn drain(&mut self) -> Vec<UiEvent> {
        drain_inbox()
    }

    fn rect(&self) -> io::Result<Rect> {
        LayeredWindow::rect(self)
    }

    fn present(&mut self, frame: &Frame) -> io::Result<()> {
        LayeredWindow::present(self, frame)
    }

    fn move_to(&mut self, pos: Point) -> io::Result<()> {
        LayeredWindow::move_to(self, pos.x, pos.y)
    }

    fn set_click_through(&mut self, on: bool) -> io::Result<()> {
        LayeredWindow::set_click_through(self, on)
    }

    fn capture_mouse(&mut self, on: bool) {
        LayeredWindow::capture_mouse(self, on)
    }

    fn popup_menu(&mut self, items: &[&str]) -> io::Result<Option<usize>> {
        LayeredWindow::popup_menu(self, items)
    }

    fn dpi_scale(&self) -> f32 {
        LayeredWindow::dpi_scale(self)
    }

    fn snapshot(&self) -> io::Result<Frame> {
        LayeredWindow::snapshot(self)
    }

    fn start_sensors(&mut self) -> io::Result<SensorReport> {
        LayeredWindow::start_sensors(self)
    }

    fn rearm_sensors(&mut self) -> io::Result<()> {
        LayeredWindow::rearm_sensors(self)
    }
}
