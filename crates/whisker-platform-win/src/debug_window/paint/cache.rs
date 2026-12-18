//! 调试窗口滚动视口静态背景的离屏 DIB 缓存与光栅化构建。

use std::ptr::null_mut;

use whisker_render::{
    frame::Frame,
    ui::{InputSpec, PanelSurface, controls::render_panel_bg},
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC,
    HGDIOBJ, SelectObject,
};

use super::{
    ID_DIRECT_EDIT_BASE, ID_OV_EDIT_BASE, NUM_DIRECT, NUM_OVERRIDE, PANE_CARDS, PANE_DIVIDERS,
    direct_edit_rect, override_edit_rect,
};
use crate::{
    top_down_bgra_info,
    ui::{dpi_scale, theme},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PaneCacheKey {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) dpi: i32,
    pub(super) dark: bool,
    pub(super) focused_id: i32,
    pub(super) ov_enabled_mask: u16,
}

/// 滚动视口整幅静态背景（卡片、分隔线与输入框描边）的离屏 DIB 缓存。
pub(in crate::debug_window) struct PaneBgCache {
    pub(super) key: PaneCacheKey,
    pub(super) mem_dc: HDC,
    bitmap: HBITMAP,
    old_bmp: HGDIOBJ,
}

impl Drop for PaneBgCache {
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

impl PaneBgCache {
    pub(super) unsafe fn from_frame(ref_dc: HDC, key: PaneCacheKey, frame: &Frame) -> Option<Self> {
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
                mem_dc,
                bitmap,
                old_bmp,
            })
        }
    }
}

pub(super) fn is_pane_edit_id(id: i32) -> bool {
    (ID_DIRECT_EDIT_BASE..ID_DIRECT_EDIT_BASE + NUM_DIRECT as i32).contains(&id)
        || (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id)
        || super::super::cli_bar::is_cli_edit_id(id)
}

pub(super) fn render_pane_frame(key: PaneCacheKey) -> Option<Frame> {
    let cli_edits = super::super::cli_bar::CLI_EDIT_RECTS;
    let mut inputs = Vec::with_capacity(NUM_DIRECT + NUM_OVERRIDE + cli_edits.len());
    for i in 0..NUM_DIRECT {
        let r = direct_edit_rect(i);
        inputs.push(InputSpec::new(
            r.x as f32,
            r.y as f32,
            r.w as f32,
            r.h as f32,
            key.focused_id == ID_DIRECT_EDIT_BASE + i as i32,
            true,
        ));
    }
    for oi in 0..NUM_OVERRIDE {
        let r = override_edit_rect(oi);
        let enabled = (key.ov_enabled_mask & (1u16 << oi)) != 0;
        inputs.push(InputSpec::new(
            r.x as f32,
            r.y as f32,
            r.w as f32,
            r.h as f32,
            key.focused_id == ID_OV_EDIT_BASE + oi as i32,
            enabled,
        ));
    }
    for (id, r) in cli_edits {
        inputs.push(InputSpec::new(
            r.x as f32,
            r.y as f32,
            r.w as f32,
            r.h as f32,
            key.focused_id == id,
            true,
        ));
    }
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: &PANE_CARDS,
        dividers: &PANE_DIVIDERS,
        inputs: &inputs,
    };
    render_panel_bg(key.width, key.height, dpi_scale(key.dpi), t, &surface)
}
