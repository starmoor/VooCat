//! 屏幕截取：把屏幕上一块矩形抓成 Frame。会话没有连接显示设备时整屏抓取会失败，比如 RDP 断开后的会话。
//! 这时改用 `window::snapshot` 让窗口自己交出合成后的内容。

use std::io;

use whisker_core::geom::Rect;
use whisker_render::frame::Frame;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GdiFlush, GetDC, GetDIBits, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SRCCOPY,
    SelectObject,
};

use crate::{to_io, top_down_bgra_info};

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

/// 采样屏幕矩形下层背景（不带 `CAPTUREBLT`，自动跳过 `WS_EX_LAYERED` 置顶猫窗）的中位相对亮度。
pub fn sample_background_luma(region: Rect) -> Option<f32> {
    if region.w <= 0 || region.h <= 0 {
        return None;
    }
    // 将单次采样区域限制在中心 384×384 以内，避免大窗口下分配过大位图。
    let max_side = 384;
    let w = region.w.min(max_side);
    let h = region.h.min(max_side);
    let x = region.x.saturating_add((region.w - w) / 2);
    let y = region.y.saturating_add((region.h - h) / 2);
    // SAFETY: 取整屏 DC，用完立刻归还。
    let screen = unsafe { GetDC(None) };
    if screen.is_invalid() {
        return None;
    }
    let result = with_bitmap(screen, w, h, |mem, _bitmap| {
        // SAFETY: mem 与 screen 均有效；仅用 SRCCOPY 跳过分层置顶窗，避免采到猫自身造成闪烁。
        unsafe { BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY) }.map_err(to_io)
    });
    // SAFETY: 与上面的 GetDC 成对。
    unsafe {
        ReleaseDC(None, screen);
    }
    result.ok().and_then(|frame| frame.sample_median_luma(5))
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
    let mut bmi = top_down_bgra_info(width, height);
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
