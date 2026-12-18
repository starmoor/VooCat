//! 弹出菜单生命周期守卫：退出消息循环时成对释放捕获、窗口、DIB 资源并恢复前景焦点。

use std::sync::atomic::Ordering;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetForegroundWindow, PostMessageW, SetForegroundWindow, WM_NULL,
};

use super::{ACTIVE_MENU, MENU_HWND};

pub(super) struct MenuGuard {
    pub(super) hwnd: HWND,
    pub(super) mem_dc: HDC,
    pub(super) bitmap: HBITMAP,
    pub(super) old_bitmap: HGDIOBJ,
    pub(super) owner: HWND,
    pub(super) previous_fg: HWND,
}

impl Drop for MenuGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_MENU.try_with(|slot| {
            let _ = slot.try_borrow_mut().map(|mut g| g.take());
        });
        MENU_HWND.store(0, Ordering::Relaxed);
        // SAFETY: 所有句柄均由 popup() 在主 UI 线程创建并独占持有。
        unsafe {
            if !self.hwnd.is_invalid() && GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.mem_dc.is_invalid() {
                SelectObject(self.mem_dc, self.old_bitmap);
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.owner.is_invalid() {
                let _ = PostMessageW(Some(self.owner), WM_NULL, WPARAM(0), LPARAM(0));
            }
            let fg = GetForegroundWindow();
            if !self.previous_fg.is_invalid()
                && self.previous_fg != self.owner
                && (fg == self.owner || fg == self.hwnd)
            {
                let _ = SetForegroundWindow(self.previous_fg);
            }
        }
    }
}
