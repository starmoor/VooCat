//! 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。
//! 消息泵也在这里：窗口消息翻成 UiEvent 放进线程本地收件箱，主循环按需取走。
//! 子模块导航：消息过程与帧定时器 `pump`、窗口类注册与 `Surface` 实现 `surface`。

use std::{
    cell::{Cell, RefCell},
    io,
    ptr::null_mut,
};

use whisker_core::geom::{Point, Rect};
use whisker_platform::{info::SensorReport, surface::Surface};
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HBITMAP, HBRUSH, HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{rect_from_win32, register_window_class, to_io, to_wide, top_down_bgra_info};

mod pump;
mod surface;
pub(crate) use pump::push;
use pump::{QUIT, TASKBAR_CREATED_MSG, TRAY, TRAY_TIP, wndproc};
pub use pump::{drain_inbox, init_dpi, pump};
pub(crate) use surface::create_dib;
use surface::register_class;

const CLASS_NAME: &str = "VooCatPetWindow";
/// 让 PrintWindow 连 DWM 合成后的内容一起交出来。
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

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
    PET_HWND
        .try_with(|slot| slot.get() != 0 && slot.get() == hwnd.0 as isize)
        .unwrap_or(false)
}

pub(super) fn pet_hwnd() -> HWND {
    let raw = PET_HWND.try_with(Cell::get).unwrap_or(0);
    HWND(raw as *mut core::ffi::c_void)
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
    session_notified: bool,
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        // 释放实时调试窗口、开箱输入窗与快捷聊天栏（如果曾打开过）。
        crate::debug_window::destroy();
        crate::onboard_input::destroy();
        crate::chat_input::destroy();
        crate::ui::cleanup();
        // 先卸掉系统托盘图标，避免窗口销毁后托盘留下幽灵图标。
        let _ = TRAY.try_with(|slot| slot.borrow_mut().take());
        // SAFETY: 这些句柄都由本对象创建并独占持有。
        unsafe {
            if self.session_notified {
                let _ = WTSUnRegisterSessionNotification(self.hwnd);
                self.session_notified = false;
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = DestroyWindow(self.hwnd);
            self.destroy_dib();
        }
        // 窗口没了，主线程就不再派发消息，可低级钩子要等这条线程回话。
        // 多留一刻，全系统的键鼠输入就跟着卡一刻，所以当场卸掉，不等线程结束。
        let _ = SENSORS.try_with(|slot| {
            let _ = slot.try_borrow_mut().map(|mut g| g.take());
        });
        if is_pet_window(self.hwnd) {
            // 句柄值会被系统回收再用，留着旧值会把别人的窗口当成自己。
            let _ = PET_HWND.try_with(|slot| slot.set(0));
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
                session_notified: false,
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
        Ok(rect_from_win32(r))
    }

    /// 所在显示器的缩放，96 DPI 为 1.0。
    pub fn dpi_scale(&self) -> f32 {
        crate::ui::dpi_scale(crate::ui::dpi_for_window(self.hwnd))
    }

    /// 把一帧画上屏。帧的尺寸与窗口不同时会先改窗口尺寸。
    pub fn present(&mut self, frame: &Frame) -> io::Result<()> {
        let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "帧尺寸超出 Win32 范围",
            ));
        };
        if w <= 0 || h <= 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "帧尺寸必须为正",
            ));
        }
        let len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "帧字节数溢出"))?;
        if frame.rgba.len() != len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("帧缓冲长度 {} 与尺寸 {}x{} 不匹配", frame.rgba.len(), w, h),
            ));
        }
        if w != self.width || h != self.height {
            self.resize(w, h)?;
        }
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
        pump::set_capturing(on);
        // SAFETY: hwnd 有效。
        unsafe {
            if on {
                SetCapture(self.hwnd);
            } else {
                let _ = ReleaseCapture();
            }
        }
    }

    /// 在光标处弹出 macOS 15 风格自绘菜单（字体不可用时回退原生 Win32 菜单），返回选中项下标。
    pub fn popup_menu(&self, items: &[&str]) -> io::Result<Option<usize>> {
        if let Some(picked) = crate::ui::menu::popup(self.hwnd, items)? {
            return Ok(picked);
        }
        self.popup_menu_native(items)
    }

    fn popup_menu_native(&self, items: &[&str]) -> io::Result<Option<usize>> {
        // SAFETY: 菜单句柄在本函数内创建并销毁。
        unsafe {
            let menu = CreatePopupMenu().map_err(to_io)?;
            let mut built = Ok(());
            for (i, item) in items.iter().enumerate() {
                let appended = if *item == "-" {
                    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())
                } else if let Some(label) = item.strip_prefix("[x] ") {
                    let text = to_wide(label);
                    AppendMenuW(menu, MF_STRING | MF_CHECKED, i + 1, PCWSTR(text.as_ptr()))
                } else {
                    let text = to_wide(item);
                    AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(text.as_ptr()))
                };
                if let Err(e) = appended {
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
