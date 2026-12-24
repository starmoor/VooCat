//! 独立发言气泡分层弹窗：脱离宠物缩放，按系统 DPI 独立渲染透明气泡、支持鼠标穿透与按钮点击回传。

use std::{
    cell::{Cell, RefCell},
    io,
    ptr::null_mut,
};

use whisker_core::geom::Point;
use whisker_render::frame::Frame;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, DeleteDC, DeleteObject, HBITMAP, HBRUSH, HDC,
    HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{register_window_class, to_io, to_wide};

const CLASS_NAME: &str = "VooCatSpeechBubbleWindow";

struct BubbleWindow {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut core::ffi::c_void,
    width: i32,
    height: i32,
    visible: bool,
    clickable: bool,
}

impl BubbleWindow {
    fn create(x: i32, y: i32, width: i32, height: i32) -> io::Result<Self> {
        let class = to_wide(CLASS_NAME);
        // SAFETY: 类名与模块句柄在调用期间有效，出错分支已释放所有窗口与 GDI 资源。
        unsafe {
            let instance = GetModuleHandleW(None).map_err(to_io)?;
            register_window_class(
                PCWSTR(class.as_ptr()),
                HINSTANCE(instance.0),
                WNDCLASS_STYLES(0),
                Some(wndproc),
                HBRUSH::default(),
            )?;
            let owner = crate::window::pet_hwnd();
            let owner_opt = (!owner.is_invalid()).then_some(owner);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                x,
                y,
                width.max(1),
                height.max(1),
                owner_opt,
                None,
                Some(HINSTANCE(instance.0)),
                None,
            )
            .map_err(to_io)?;
            let dib = match crate::window::create_dib(width.max(1), height.max(1)) {
                Ok(dib) => dib,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            let _ = BUBBLE_HWND.try_with(|slot| slot.set(hwnd.0 as isize));
            Ok(Self {
                hwnd,
                mem_dc: dib.0,
                bitmap: dib.1,
                old_bitmap: dib.2,
                bits: dib.3,
                width: width.max(1),
                height: height.max(1),
                visible: false,
                clickable: false,
            })
        }
    }

    fn destroy_dib(&mut self) {
        // SAFETY: 所有 GDI 句柄由本结构体在 UI 线程独占持有。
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

    fn resize_dib(&mut self, width: i32, height: i32) -> io::Result<()> {
        let dib = crate::window::create_dib(width, height)?;
        self.destroy_dib();
        self.mem_dc = dib.0;
        self.bitmap = dib.1;
        self.old_bitmap = dib.2;
        self.bits = dib.3;
        self.width = width;
        self.height = height;
        Ok(())
    }

    fn set_clickable(&mut self, clickable: bool) -> io::Result<()> {
        if self.clickable == clickable {
            return Ok(());
        }
        // SAFETY: `self.hwnd` 为当前线程有效的顶层分层窗口句柄。
        unsafe {
            let current = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            if current == 0 {
                return Err(io::Error::last_os_error());
            }
            let style = WINDOW_EX_STYLE(current as u32);
            let next = if clickable {
                style & !WS_EX_TRANSPARENT
            } else {
                style | WS_EX_TRANSPARENT
            };
            if SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next.0 as isize) == 0 {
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
        self.clickable = clickable;
        let _ = BUBBLE_CLICKABLE.try_with(|c| c.set(clickable));
        Ok(())
    }

    fn present(&mut self, pos: Point, frame: &Frame, clickable: bool) -> io::Result<()> {
        let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "气泡帧尺寸超出 Win32 范围",
            ));
        };
        if w <= 0 || h <= 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "气泡帧尺寸必须为正",
            ));
        }
        let len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "气泡帧字节数溢出"))?;
        if frame.rgba.len() != len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "气泡帧缓冲长度 {} 与尺寸 {}x{} 不匹配",
                    frame.rgba.len(),
                    w,
                    h
                ),
            ));
        }
        if w != self.width || h != self.height {
            self.resize_dib(w, h)?;
        }
        self.set_clickable(clickable)?;
        // SAFETY: `self.bits` 指向刚按 `w × h` 分配好的 32 位 BGRA DIB 内存。
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u8, len) };
        frame.copy_as_bgra(dst);
        // SAFETY: `self.mem_dc` 选中了与 `self.bits` 匹配的 DIB，原子更新位置、尺寸与像素。
        unsafe {
            let pt_dst = POINT { x: pos.x, y: pos.y };
            let size = SIZE { cx: w, cy: h };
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
                Some(&pt_dst),
                Some(&size),
                Some(self.mem_dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .map_err(to_io)?;
            if !self.visible {
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                )
                .map_err(to_io)?;
                self.visible = true;
            }
        }
        Ok(())
    }

    fn move_to(&mut self, pos: Point) -> io::Result<()> {
        if !self.visible {
            return Ok(());
        }
        // SAFETY: `self.hwnd` 有效且保持既有 Z 序，不抢焦点、不反复重排 Topmost。
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                pos.x,
                pos.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .map_err(to_io)
        }
    }

    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        // SAFETY: `self.hwnd` 有效。
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
    }

    fn destroy(mut self) {
        // SAFETY: 销毁当前 UI 线程独占持有的气泡窗口与 DIB。
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = DestroyWindow(self.hwnd);
        }
        self.destroy_dib();
        let _ = BUBBLE_HWND.try_with(|slot| slot.set(0));
        let _ = BUBBLE_CLICKABLE.try_with(|c| c.set(false));
    }
}

thread_local! {
    static WINDOW: RefCell<Option<BubbleWindow>> = const { RefCell::new(None) };
    static BUBBLE_HWND: Cell<isize> = const { Cell::new(0) };
    static BUBBLE_CLICKABLE: Cell<bool> = const { Cell::new(false) };
    static CLICKS: RefCell<Vec<Point>> = const { RefCell::new(Vec::new()) };
}

/// 判断给定句柄是否为本进程的独立发言气泡弹窗（供前台/焦点过滤排除）。
pub(crate) fn is_bubble_window(hwnd: HWND) -> bool {
    BUBBLE_HWND
        .try_with(|slot| slot.get() != 0 && slot.get() == hwnd.0 as isize)
        .unwrap_or(false)
}

/// 校验槽位中的窗口句柄是否仍有效；若已被外部销毁则释放 DIB 并清空槽位，避免悬空句柄循环报错。
fn drop_if_destroyed(guard: &mut Option<BubbleWindow>) {
    // SAFETY: `IsWindow` 为只读句柄有效性校验。
    let stale = guard
        .as_ref()
        .is_some_and(|win| !unsafe { IsWindow(Some(win.hwnd)).as_bool() });
    if stale && let Some(mut win) = guard.take() {
        win.destroy_dib();
        let _ = BUBBLE_HWND.try_with(|slot| slot.set(0));
        let _ = BUBBLE_CLICKABLE.try_with(|c| c.set(false));
    }
}

/// 同步独立发言气泡弹窗的位置、像素与可点击态；首次调用或窗口被外部销毁时按需建窗。
pub(crate) fn sync(pos: Point, frame: &Frame, clickable: bool) -> io::Result<()> {
    WINDOW.with(|slot| {
        let mut guard = slot.borrow_mut();
        drop_if_destroyed(&mut guard);
        if guard.is_none() {
            let w = i32::try_from(frame.width).unwrap_or(1).max(1);
            let h = i32::try_from(frame.height).unwrap_or(1).max(1);
            *guard = Some(BubbleWindow::create(pos.x, pos.y, w, h)?);
        }
        if let Some(win) = guard.as_mut() {
            win.present(pos, frame, clickable)?;
        }
        Ok(())
    })
}

/// 仅移动已显示的独立发言气泡弹窗到新屏幕坐标。
pub(crate) fn move_to(pos: Point) -> io::Result<()> {
    WINDOW.with(|slot| {
        let mut guard = slot.borrow_mut();
        drop_if_destroyed(&mut guard);
        if let Some(win) = guard.as_mut() {
            win.move_to(pos)?;
        }
        Ok(())
    })
}

/// 隐藏独立发言气泡弹窗并清空残留点击队列。
pub(crate) fn hide() {
    let _ = WINDOW.try_with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut()
            && let Some(win) = guard.as_mut()
        {
            win.hide();
        }
    });
    let _ = CLICKS.try_with(|q| {
        if let Ok(mut clicks) = q.try_borrow_mut() {
            clicks.clear();
        }
    });
}

/// 取走独立发言气泡弹窗的局部物理像素点击队列。
pub(crate) fn drain_clicks() -> Vec<Point> {
    CLICKS
        .try_with(|q| q.try_borrow_mut().map(|mut v| std::mem::take(&mut *v)).ok())
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// 销毁独立发言气泡弹窗并释放 GDI 资源（在主宠物窗口退出/析构时调用）。
pub(crate) fn destroy() {
    let _ = WINDOW.try_with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut()
            && let Some(win) = guard.take()
        {
            win.destroy();
        }
    });
    let _ = CLICKS.try_with(|q| {
        if let Ok(mut clicks) = q.try_borrow_mut() {
            clicks.clear();
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| unsafe { wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let _ = CLICKS.try_with(|q| {
                if let Ok(mut clicks) = q.try_borrow_mut() {
                    clicks.push(Point::new(x, y));
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let clickable = BUBBLE_CLICKABLE.try_with(Cell::get).unwrap_or(false);
            let cursor_id = if clickable { IDC_HAND } else { IDC_ARROW };
            // SAFETY: 加载系统标准光标并设置当前指针样式。
            if let Ok(cursor) = unsafe { LoadCursorW(None, cursor_id) } {
                unsafe { SetCursor(Some(cursor)) };
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => {
            let _ = BUBBLE_HWND.try_with(|slot| {
                if slot.get() == hwnd.0 as isize {
                    slot.set(0);
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
