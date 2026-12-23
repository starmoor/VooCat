//! 系统托盘图标：挂在宠物窗口句柄上，右键弹托盘菜单、双击开设置，资源管理器重启后自动补挂。

use std::{io, mem::size_of};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO, IDI_APPLICATION, LoadIconW, WM_APP,
};
use windows::core::GUID;

/// 托盘图标回调给宠物窗口的消息编号。
pub(crate) const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;

pub(crate) struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    owned_icon: bool,
}

impl TrayIcon {
    /// 在系统托盘挂上图标。失败时不影响宠物窗口本身运行，由调用方决定是否忽略。
    pub(crate) fn add(hwnd: HWND, tip: &str) -> io::Result<TrayIcon> {
        let (icon, owned_icon) = match create_cat_icon() {
            Some(icon) => (icon, true),
            None => {
                // SAFETY: 加载系统默认应用图标，不归本结构释放。
                let fallback = unsafe { LoadIconW(None, IDI_APPLICATION) }.map_err(crate::to_io)?;
                (fallback, false)
            }
        };
        let tray = TrayIcon {
            hwnd,
            icon,
            owned_icon,
        };
        if !tray.register(tip) {
            return Err(io::Error::other("注册系统托盘图标失败"));
        }
        Ok(tray)
    }

    /// 资源管理器重启收到 `TaskbarCreated` 时重新挂回托盘图标。
    pub(crate) fn readd(&self, tip: &str) {
        let _ = self.register(tip);
    }

    /// 查询系统托盘图标在屏幕上的物理像素矩形，用于将悬停状态卡贴齐到图标上方。
    pub(crate) fn rect(&self) -> Option<RECT> {
        let ident = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            guidItem: GUID::zeroed(),
        };
        // SAFETY: ident 已按结构体大小初始化且句柄有效。
        let rc = unsafe { Shell_NotifyIconGetRect(&ident) }.ok()?;
        (rc.right > rc.left && rc.bottom > rc.top).then_some(rc)
    }

    fn register(&self, _tip: &str) -> bool {
        let mut nid = self.base_data();
        // 省略 NIF_TIP 以避免系统原生文字气泡遮挡自定义的毛玻璃悬停状态卡。
        nid.uFlags = NIF_MESSAGE | NIF_ICON;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = self.icon;
        // SAFETY: nid 已按结构体大小初始化且 hwnd、hIcon 有效。
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool()
    }

    fn base_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            ..Default::default()
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = self.base_data();
        // SAFETY: 卸掉本结构挂上的托盘图标并释放自建 HICON。
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if self.owned_icon && !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// 程序化画一枚 16×16 的橘猫头图标，不额外带 `.ico` 资源文件。
fn create_cat_icon() -> Option<HICON> {
    const SIZE: i32 = 16;
    let bmi = crate::top_down_bgra_info(SIZE, SIZE);
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: GDI 位图在本函数返回前全部释放。
    unsafe {
        let color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return None;
        }
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = x as f32 - 7.5;
                let dy = y as f32 - 9.0;
                let in_face = dx * dx + dy * dy <= 34.0;
                let in_left_ear = (2..=6).contains(&x) && (1..=6).contains(&y) && y >= (x - 1);
                let in_right_ear = (9..=13).contains(&x) && (1..=6).contains(&y) && y >= (14 - x);
                let is_eye = (y == 8 || y == 9) && (x == 5 || x == 10);
                let is_nose = y == 11 && (x == 7 || x == 8);
                let bgra = if is_eye {
                    [35u8, 35, 45, 255]
                } else if is_nose {
                    [155u8, 130, 235, 255]
                } else if in_face || in_left_ear || in_right_ear {
                    [72u8, 158, 240, 255]
                } else {
                    [0u8, 0, 0, 0]
                };
                let idx = ((y * SIZE + x) * 4) as usize;
                pixels[idx..idx + 4].copy_from_slice(&bgra);
            }
        }
        let mask = CreateBitmap(SIZE, SIZE, 1, 1, None);
        if mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return None;
        }
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let _ = DeleteObject(HGDIOBJ(color.0));
        icon
    }
}
