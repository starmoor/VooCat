//! 分层窗口上屏、移动、穿透切换、鼠标捕获与 DIB 尺寸调整实现。

use std::{io, ptr::null_mut};

use whisker_render::frame::Frame;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ,
    SelectObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{LayeredWindow, create_dib, pump};
use crate::to_io;

impl LayeredWindow {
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
    pub(super) fn destroy_dib(&mut self) {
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
