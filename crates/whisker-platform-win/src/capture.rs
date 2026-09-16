//! 屏幕截取：把屏幕上一块矩形抓成 Frame。只有交互会话里抓得到真实桌面，session 0 抓到的是黑的。

use std::{io, mem::size_of};

use whisker_core::geom::Rect;
use whisker_render::frame::Frame;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, GetDIBits, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};

pub fn capture_region(region: Rect) -> io::Result<Frame> {
    if region.w <= 0 || region.h <= 0 || region.w as u64 * region.h as u64 > 64 * 1024 * 1024 {
        return Err(io::Error::other("截取区域尺寸非法"));
    }
    // SAFETY: 取整屏 DC，用完立刻归还。
    let screen = unsafe { GetDC(None) };
    if screen.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: screen 有效；其余资源的创建、释放都在这个函数内成对出现。
    let result = capture_with(screen, region);
    // SAFETY: 与上面的 GetDC 成对。
    unsafe {
        ReleaseDC(None, screen);
    }
    result
}

fn capture_with(screen: HDC, region: Rect) -> io::Result<Frame> {
    // SAFETY: screen 由调用方取来并在本函数返回后归还；下面每个 GDI 资源在出错分支里都成对释放。
    unsafe {
        let mem = CreateCompatibleDC(Some(screen));
        if mem.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        let bitmap = CreateCompatibleBitmap(screen, region.w, region.h);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem);
            return Err(io::Error::last_os_error());
        }
        let old = SelectObject(mem, HGDIOBJ(bitmap.0));
        let copied = BitBlt(
            mem,
            0,
            0,
            region.w,
            region.h,
            Some(screen),
            region.x,
            region.y,
            SRCCOPY,
        );
        let _ = GdiFlush();
        // GetDIBits 要求位图此刻不被任何 DC 选中。
        SelectObject(mem, old);

        let mut pixels = vec![0u8; region.w as usize * region.h as usize * 4];
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = region.w;
        // 负高度表示自上而下存放。
        bmi.bmiHeader.biHeight = -region.h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0 as u32;

        let lines = if copied.is_ok() {
            GetDIBits(
                mem,
                bitmap,
                0,
                region.h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(mem);

        copied.map_err(crate::to_io)?;
        if lines != region.h {
            return Err(io::Error::other(format!(
                "GetDIBits 只取到 {lines} 行，应为 {}",
                region.h
            )));
        }
        // 屏幕像素的 alpha 没有定义，一律当不透明；BGRA 换成 RGBA。不透明时预乘与否结果相同。
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        Ok(Frame {
            width: region.w as u32,
            height: region.h as u32,
            rgba: pixels,
        })
    }
}
