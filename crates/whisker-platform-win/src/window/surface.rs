//! 宠物窗口的 Win32 窗口类注册、DIB 位图创建与 `Surface` trait 实现。

use super::*;

/// 类只需要注册一次。重复注册返回的错误是“类已存在”，那不算失败。
pub(super) fn register_class(
    class: &[u16],
    instance: windows::Win32::Foundation::HMODULE,
) -> io::Result<()> {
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

pub(super) fn create_dib(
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
