//! 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。
//! 消息泵也在这里：窗口消息翻成 UiEvent 放进线程本地收件箱，主循环按需取走。
//! 子模块导航：上屏与窗口操作 `ops`、消息过程与帧定时器 `pump`、窗口类注册与 `Surface` 实现 `surface`、右键菜单 `menu`、全局钩子 `sensors`。

use std::{cell::Cell, io, ptr::null_mut};

use whisker_core::geom::{Point, Rect};
use whisker_platform::{info::SensorReport, surface::Surface};
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{HINSTANCE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HBRUSH, HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::WTSUnRegisterSessionNotification;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{rect_from_win32, register_window_class, to_io, to_wide, top_down_bgra_info};

mod menu;
mod ops;
mod pump;
mod sensors;
mod surface;
use pump::{QUIT, TASKBAR_CREATED_MSG, TRAY, TRAY_TIP, wndproc};
pub use pump::{drain_inbox, init_dpi, pump};
pub(crate) use pump::{push, tray_icon_rect};
pub(crate) use surface::create_dib;
use surface::register_class;

const CLASS_NAME: &str = "VooCatPetWindow";
/// 让 PrintWindow 连 DWM 合成后的内容一起交出来。
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

thread_local! {
    /// 宠物窗口自己的句柄，按整数存。枚举桌面窗口时靠它把自己排除。
    static PET_HWND: Cell<isize> = const { Cell::new(0) };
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
        // 释放实时调试窗口、开箱输入窗、快捷聊天栏、独立发言气泡与托盘悬停状态卡（如果曾打开过）。
        crate::debug_window::destroy();
        crate::onboard_input::destroy();
        crate::chat_input::destroy();
        crate::bubble_window::destroy();
        crate::cat_attributes_dialog::hide_hover();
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
        sensors::clear_sensors();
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
}
