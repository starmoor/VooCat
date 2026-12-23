//! 滚动视口静态背景离屏 DIB 缓存与聚焦输入框焦点环局部叠加绘制。

use std::ptr::null_mut;

use whisker_render::{
    frame::Frame,
    ui::{InputSpec, PanelSurface, Theme, controls::render_panel_bg},
};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP,
    HDC, HGDIOBJ, SRCCOPY, SelectObject,
};

use crate::{
    top_down_bgra_info,
    ui::{blit_frame, dpi_scale, scale_dpi},
};

/// 滚动视口整幅静态背景（卡片、分隔线与未聚焦输入框描边）的离屏 DIB 缓存。
pub(crate) struct OffscreenBgCache {
    pub(crate) key: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bmp: HGDIOBJ,
}

impl Drop for OffscreenBgCache {
    fn drop(&mut self) {
        // SAFETY: 句柄成对创建于 UI 线程，先选回旧位图再释放 DIB 与内存 DC。
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_bmp.is_invalid() {
                    let _ = SelectObject(self.mem_dc, self.old_bmp);
                }
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

impl OffscreenBgCache {
    /// 将离屏 RGBA 帧上传为 32 位 BGRA DIB 缓存。
    pub(crate) unsafe fn from_frame(ref_dc: HDC, key: u64, frame: &Frame) -> Option<Self> {
        let w = i32::try_from(frame.width).ok()?;
        let h = i32::try_from(frame.height).ok()?;
        let len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        if w <= 0 || h <= 0 || len != frame.rgba.len() {
            return None;
        }
        // SAFETY: 各 GDI 对象在错误分支中成对释放，`bits` 指向有效 `len` 字节 DIB 缓冲区。
        unsafe {
            let mem_dc = CreateCompatibleDC(Some(ref_dc));
            if mem_dc.is_invalid() {
                return None;
            }
            let bmi = top_down_bgra_info(w, h);
            let mut bits: *mut core::ffi::c_void = null_mut();
            let Ok(bitmap) =
                CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let dst = core::slice::from_raw_parts_mut(bits.cast::<u8>(), len);
            frame.copy_as_bgra(dst);
            let old_bmp = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
            Some(Self {
                key,
                width: frame.width,
                height: frame.height,
                mem_dc,
                bitmap,
                old_bmp,
            })
        }
    }

    /// 仅对 `ps_paint` 脏矩形按 `scroll_pos` 执行内存 `BitBlt`，避免滚动时整帧重绘。
    pub(crate) unsafe fn blit_dirty(
        &self,
        hdc: HDC,
        pane_w: u32,
        pane_h: u32,
        ps_paint: RECT,
        scroll_pos: i32,
    ) {
        let dx = ps_paint.left.clamp(0, pane_w as i32);
        let dy = ps_paint.top.clamp(0, pane_h as i32);
        let bw = ps_paint.right.clamp(dx, pane_w as i32) - dx;
        let bh = ps_paint.bottom.clamp(dy, pane_h as i32) - dy;
        let src_y = scroll_pos.saturating_add(dy).max(0);
        let cw = bw.min((self.width as i32).saturating_sub(dx).max(0));
        let ch = bh.min((self.height as i32).saturating_sub(src_y).max(0));
        if cw > 0 && ch > 0 {
            // SAFETY: BitBlt 同步拷贝内存 DIB，不触发窗口消息重入。
            unsafe {
                let _ = BitBlt(hdc, dx, dy, cw, ch, Some(self.mem_dc), dx, src_y, SRCCOPY);
            }
        }
    }
}

/// 仅对单个获得焦点的输入框局部光栅化其聚焦光晕外框并贴图，避免切焦点时整页重建 DIB 缓存。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_focus_ring_overlay(
    hdc: HDC,
    dpi: i32,
    scroll_pos: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    enabled: bool,
    t: &Theme,
) {
    const PAD: i32 = 4;
    let pw = scale_dpi(w + PAD * 2, dpi).max(1) as u32;
    let ph = scale_dpi(h + PAD * 2, dpi).max(1) as u32;
    let local_input = InputSpec::new(PAD as f32, PAD as f32, w as f32, h as f32, true, enabled);
    let surface = PanelSurface {
        bg: t.card_bg,
        cards: &[],
        dividers: &[],
        inputs: &[local_input],
    };
    if let Some(frame) = render_panel_bg(pw, ph, dpi_scale(dpi), t, &surface) {
        let dst_x = scale_dpi(x - PAD, dpi);
        let dst_y = scale_dpi(y - PAD, dpi) - scroll_pos;
        unsafe { blit_frame(hdc, dst_x, dst_y, &frame) };
    }
}
