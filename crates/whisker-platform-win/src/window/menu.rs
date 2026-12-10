//! 宠物窗口右键菜单弹出实现：优先使用自绘菜单，不可用时回退原生 Win32 弹出菜单。

use std::io;

use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_NULL,
};
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

use super::LayeredWindow;

impl LayeredWindow {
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
}
