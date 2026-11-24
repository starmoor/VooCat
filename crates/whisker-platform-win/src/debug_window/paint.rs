//! 调试窗口的 macOS 15 分组卡片几何、离屏缓存滚动背景绘制与焦点环辅助。
//! 子模块导航：宿主底栏绘制、控件着色与外观热更新 `controls`。

use std::ptr::null_mut;

use whisker_render::{
    frame::Frame,
    ui::{CardSpec, DividerSpec, InputSpec, PanelSurface, controls::render_panel_bg},
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, EndPaint, HBITMAP, HDC, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SRCCOPY,
    SelectObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::{
    top_down_bgra_info,
    ui::{blit_frame, dpi_scale, scale_dpi, theme},
};

use super::{
    CONTENT_H_LOGICAL, DEBUG_WIN, ID_DIRECT_EDIT_BASE, ID_OV_EDIT_BASE, NUM_DIRECT, NUM_OVERRIDE,
};

mod controls;

pub(crate) use controls::refresh_appearance;
pub(super) use controls::{handle_ctlcolor, handle_draw_item, paint_host};

#[derive(Clone, Copy)]
pub(super) struct LRect {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl LRect {
    pub(super) const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub(super) const fn edit_inner(self) -> Self {
        Self::new(self.x + 4, self.y + 2, self.w - 8, self.h - 4)
    }
}

pub(super) const LX: i32 = 20;
pub(super) const MX: i32 = 312;
pub(super) const RX: i32 = 644;

const PANE_CARDS: [CardSpec; 10] = [
    CardSpec::new(10.0, 10.0, 282.0, 194.0),   // 基础数值
    CardSpec::new(10.0, 212.0, 282.0, 124.0),  // 性格
    CardSpec::new(10.0, 344.0, 282.0, 82.0),   // 计算值
    CardSpec::new(10.0, 434.0, 282.0, 106.0),  // 位置与连跳
    CardSpec::new(302.0, 10.0, 322.0, 202.0),  // 跳跃包络
    CardSpec::new(302.0, 220.0, 322.0, 178.0), // 自主动作权重
    CardSpec::new(302.0, 406.0, 322.0, 134.0), // 调试开关与穿窗实验
    CardSpec::new(634.0, 10.0, 262.0, 208.0),  // 动作直触列表
    CardSpec::new(634.0, 226.0, 262.0, 110.0), // 陪伴状态（番茄钟 / 记忆）
    CardSpec::new(634.0, 344.0, 262.0, 382.0), // 地形与运行遥测
];

const PANE_DIVIDERS: [DividerSpec; 1] = [DividerSpec {
    x0: 312.0,
    x1: 614.0,
    y: 463.0,
}];

/// 返回第 `i` 个直接数值输入框的外围逻辑描框矩形。
pub(super) fn direct_edit_rect(i: usize) -> LRect {
    if i < 7 {
        LRect::new(LX + 90, 40 + i as i32 * 23, 74, 21)
    } else if i < 11 {
        LRect::new(LX + 90, 242 + (i - 7) as i32 * 23, 74, 21)
    } else {
        LRect::new(LX + 90, 464 + (i - 11) as i32 * 24, 74, 21)
    }
}

/// 返回第 `oi` 个覆写数值输入框的外围逻辑描框矩形。
pub(super) fn override_edit_rect(oi: usize) -> LRect {
    if oi < 2 {
        LRect::new(LX + 90, 374 + oi as i32 * 24, 66, 21)
    } else if oi < 8 {
        LRect::new(MX + 116, 65 + (oi - 2) as i32 * 24, 64, 21)
    } else {
        LRect::new(MX + 80, 275 + (oi - 8) as i32 * 24, 58, 21)
    }
}

/// 在滚动视口内局部重绘某个覆写输入框（启用态变化或焦点环切换时调用）。
pub(super) unsafe fn invalidate_pane_edit(id: i32) {
    let rect = if (ID_DIRECT_EDIT_BASE..ID_DIRECT_EDIT_BASE + NUM_DIRECT as i32).contains(&id) {
        direct_edit_rect((id - ID_DIRECT_EDIT_BASE) as usize)
    } else if (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id) {
        override_edit_rect((id - ID_OV_EDIT_BASE) as usize)
    } else {
        return;
    };
    let ctx = DEBUG_WIN
        .try_with(|s| {
            let g = s.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.ctrls.scroll_pane, w.dpi, w.scroll_pos))
        })
        .ok()
        .flatten();
    if let Some((pane, dpi, scroll_pos)) = ctx
        && !pane.is_invalid()
    {
        let pad = scale_dpi(4, dpi);
        let rc = RECT {
            left: scale_dpi(rect.x, dpi) - pad,
            top: scale_dpi(rect.y, dpi) - scroll_pos - pad,
            right: scale_dpi(rect.x + rect.w, dpi) + pad,
            bottom: scale_dpi(rect.y + rect.h, dpi) - scroll_pos + pad,
        };
        unsafe {
            let _ = InvalidateRect(Some(pane), Some(&rc), false);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PaneCacheKey {
    width: u32,
    height: u32,
    dpi: i32,
    dark: bool,
    focused_id: i32,
    ov_enabled_mask: u16,
}

/// 滚动视口整幅静态背景（卡片、分隔线与输入框描边）的离屏 DIB 缓存。
pub(super) struct PaneBgCache {
    key: PaneCacheKey,
    mem_dc: HDC,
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
    unsafe fn from_frame(ref_dc: HDC, key: PaneCacheKey, frame: &Frame) -> Option<Self> {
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

fn is_pane_edit_id(id: i32) -> bool {
    (ID_DIRECT_EDIT_BASE..ID_DIRECT_EDIT_BASE + NUM_DIRECT as i32).contains(&id)
        || (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id)
}

fn render_pane_frame(key: PaneCacheKey) -> Option<Frame> {
    let mut inputs = Vec::with_capacity(NUM_DIRECT + NUM_OVERRIDE);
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
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: &PANE_CARDS,
        dividers: &PANE_DIVIDERS,
        inputs: &inputs,
    };
    render_panel_bg(key.width, key.height, dpi_scale(key.dpi), t, &surface)
}

/// 绘制滚动视口背景：命中离屏缓存时仅对脏矩形按 `scroll_pos` 执行 `BitBlt`，避免滚动时整帧重绘。
pub(super) unsafe fn paint_pane(pane: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(pane, &mut ps) };
    if hdc.is_invalid() {
        unsafe {
            let _ = EndPaint(pane, &ps);
        }
        return;
    }
    let state = DEBUG_WIN
        .try_with(|s| {
            let g = s.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((
                w.dpi,
                w.scroll_pos,
                w.focused_id,
                w.ctrls.ov_edits,
                w.pane_cache.as_ref().map(|c| c.key),
            ))
        })
        .ok()
        .flatten();
    if let Some((dpi, scroll_pos, focused_id, ov_edits, cached_key)) = state {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(pane, &mut rc).is_ok() } {
            let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
            let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
            if pw > 0 && ph > 0 {
                let mut ov_mask = 0u16;
                for (oi, &edit) in ov_edits.iter().enumerate() {
                    if !edit.is_invalid() && unsafe { IsWindowEnabled(edit).as_bool() } {
                        ov_mask |= 1u16 << oi;
                    }
                }
                let key = PaneCacheKey {
                    width: pw,
                    height: (scale_dpi(CONTENT_H_LOGICAL, dpi).max(1) as u32).max(ph),
                    dpi,
                    dark: theme::is_dark(),
                    focused_id: if is_pane_edit_id(focused_id) {
                        focused_id
                    } else {
                        0
                    },
                    ov_enabled_mask: ov_mask,
                };
                let mut fallback_frame = None;
                if cached_key != Some(key) {
                    // 在不持有 DEBUG_WIN 借用时离屏光栅化并创建 DIB。
                    if let Some(frame) = render_pane_frame(key) {
                        if let Some(cache) = unsafe { PaneBgCache::from_frame(hdc, key, &frame) } {
                            let _ = DEBUG_WIN.try_with(|s| {
                                if let Ok(mut g) = s.try_borrow_mut()
                                    && let Some(w) = g.as_mut()
                                {
                                    w.pane_cache = Some(cache);
                                }
                            });
                        } else {
                            fallback_frame = Some(frame);
                        }
                    }
                }
                if let Some(frame) = fallback_frame {
                    unsafe { blit_frame(hdc, 0, -scroll_pos, &frame) };
                } else {
                    let dx = ps.rcPaint.left.clamp(0, pw as i32);
                    let dy = ps.rcPaint.top.clamp(0, ph as i32);
                    let bw = ps.rcPaint.right.clamp(dx, pw as i32) - dx;
                    let bh = ps.rcPaint.bottom.clamp(dy, ph as i32) - dy;
                    let _ = DEBUG_WIN.try_with(|s| {
                        if let Ok(g) = s.try_borrow()
                            && let Some(cache) = g.as_ref().and_then(|w| w.pane_cache.as_ref())
                            && cache.key == key
                        {
                            let src_y = scroll_pos.saturating_add(dy).max(0);
                            let cw = bw.min((cache.key.width as i32).saturating_sub(dx).max(0));
                            let ch = bh.min((cache.key.height as i32).saturating_sub(src_y).max(0));
                            if cw > 0 && ch > 0 {
                                // SAFETY: BitBlt 同步拷贝内存 DIB，不触发窗口消息重入。
                                unsafe {
                                    let _ = BitBlt(
                                        hdc,
                                        dx,
                                        dy,
                                        cw,
                                        ch,
                                        Some(cache.mem_dc),
                                        dx,
                                        src_y,
                                        SRCCOPY,
                                    );
                                }
                            }
                        }
                    });
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(pane, &ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::SurfaceRole;

    #[test]
    fn debug_pane_buttons_and_checkboxes_sit_inside_cards() {
        for i in 0..super::super::NUM_TRIGGERS {
            let col = (i % 3) as i32;
            let row = (i / 3) as i32;
            assert_eq!(
                SurfaceRole::for_rect(
                    (RX + col * 82) as f32,
                    (40 + row * 29) as f32,
                    78.0,
                    25.0,
                    &PANE_CARDS,
                ),
                SurfaceRole::Card,
                "动作直触按钮 #{i} 必须落在卡片内"
            );
        }
        for (x, y, w) in [
            (MX, 40, 302),
            (MX, 250, 302),
            (MX, 436, 146),
            (MX + 150, 436, 152),
            (MX, 515, 302),
        ] {
            assert_eq!(
                SurfaceRole::for_rect(x as f32, y as f32, w as f32, 21.0, &PANE_CARDS),
                SurfaceRole::Card
            );
        }
        for &(label, x, w, _, _) in &super::super::POMO_BTNS {
            assert_eq!(
                SurfaceRole::for_rect(
                    x as f32,
                    super::super::POMO_BTN_Y as f32,
                    w as f32,
                    super::super::POMO_BTN_H as f32,
                    &PANE_CARDS
                ),
                SurfaceRole::Card,
                "番茄钟按钮「{label}」必须落在 PANE_CARDS 卡片内"
            );
        }
    }
}
