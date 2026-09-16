//! 屏幕截取：把屏幕上一块矩形抓成 Frame。会话没有连接显示设备时整屏抓取会失败，比如 RDP 断开后的会话。
//! 这时改用 `window::snapshot` 让窗口自己交出合成后的内容。

use std::{io, mem::size_of};

use whisker_core::geom::Rect;
use whisker_render::frame::Frame;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, GetDIBits,
    HBITMAP, HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};

use crate::to_io;

pub fn capture_region(region: Rect) -> io::Result<Frame> {
    check_size(region.w, region.h)?;
    // SAFETY: 取整屏 DC，用完立刻归还。
    let screen = unsafe { GetDC(None) };
    if screen.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    let result = with_bitmap(screen, region.w, region.h, |mem, _bitmap| {
        // SAFETY: mem 与 screen 都有效。
        unsafe {
            BitBlt(
                mem,
                0,
                0,
                region.w,
                region.h,
                Some(screen),
                region.x,
                region.y,
                SRCCOPY | CAPTUREBLT,
            )
        }
        .map_err(to_io)
    });
    // SAFETY: 与上面的 GetDC 成对。
    unsafe {
        ReleaseDC(None, screen);
    }
    result
}

/// 建一块与屏幕同色深的位图，交给你画，画完读成 Frame。位图已选进 `mem`，不用再选。
pub(crate) fn with_bitmap(
    screen: HDC,
    width: i32,
    height: i32,
    draw: impl FnOnce(HDC, HBITMAP) -> io::Result<()>,
) -> io::Result<Frame> {
    check_size(width, height)?;
    // SAFETY: 每个 GDI 资源在出错分支里都成对释放。
    unsafe {
        let mem = CreateCompatibleDC(Some(screen));
        if mem.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        if bitmap.is_invalid() {
            // 先取错误码再删 DC，免得 DeleteDC 把它冲掉。
            let err = io::Error::last_os_error();
            let _ = DeleteDC(mem);
            return Err(err);
        }
        let old = SelectObject(mem, HGDIOBJ(bitmap.0));
        let drawn = draw(mem, bitmap);
        let _ = GdiFlush();
        // GetDIBits 要求位图此刻不被任何 DC 选中。
        SelectObject(mem, old);
        let frame = drawn.and_then(|()| read_bitmap(mem, bitmap, width, height));
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(mem);
        frame
    }
}

/// 把 32 位位图读成不透明的 Frame。
unsafe fn read_bitmap(mem: HDC, bitmap: HBITMAP, width: i32, height: i32) -> io::Result<Frame> {
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    // 负高度表示自上而下存放。
    bmi.bmiHeader.biHeight = -height;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    // SAFETY: 位图未选中任何 DC，缓冲区尺寸与 BITMAPINFO 一致。
    let lines = unsafe {
        GetDIBits(
            mem,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines != height {
        return Err(io::Error::other(format!(
            "GetDIBits 只取到 {lines} 行，应为 {height}"
        )));
    }
    // 屏幕像素的 alpha 没有定义，一律当不透明；BGRA 换成 RGBA。不透明时预乘与否结果相同。
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    Ok(Frame {
        width: width as u32,
        height: height as u32,
        rgba: pixels,
    })
}

fn check_size(width: i32, height: i32) -> io::Result<()> {
    if width <= 0 || height <= 0 || width as u64 * height as u64 > 64 * 1024 * 1024 {
        return Err(io::Error::other("截取区域尺寸非法"));
    }
    Ok(())
}
