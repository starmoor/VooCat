//! 调试窗口的 macOS 15 分组卡片几何、离屏缓存滚动背景绘制与焦点环辅助。
//! 子模块导航：网格常量与卡片几何 `grid`，宿主底栏绘制、控件着色与外观热更新 `controls`，离屏背景缓存 `cache`。

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::ui::{
    blit_frame, scale_dpi,
    scroll_pane::{OffscreenBgCache, invalidate_content_rect, paint_focus_ring_overlay},
    theme,
};

use super::{
    CONTENT_H_LOGICAL, DEBUG_WIN, ID_DIRECT_EDIT_BASE, ID_OV_EDIT_BASE, NUM_DIRECT, NUM_OVERRIDE,
};

mod cache;
mod controls;
mod grid;

use cache::{PaneCacheKey, focused_edit_rect, render_pane_frame};

pub(crate) use controls::refresh_appearance;
pub(super) use controls::{handle_ctlcolor, handle_draw_item, paint_host};
pub(in crate::debug_window) use grid::{
    BIO_CARD_Y, BIO_INNER_W, BIO_INNER_X, CARD_BASE, CARD_COMPUTED, CARD_ENVELOPE,
    CARD_EXPERIMENTS, CARD_PERSONALITY, CARD_POS, CARD_PROPS, CARD_SWITCHES, CARD_TELEMETRY,
    CARD_TERRAIN_ACTS, CARD_WEIGHTS, CLI_CARD_Y, CLI_INNER_X, LEFT_HINT_W, LEFT_HINT_X,
    LEFT_INNER_W, LEFT_INNER_X, LEFT_LABEL_W, LRect, PANE_CARDS, PANE_DIVIDERS, RIGHT_INNER_W,
    RIGHT_INNER_X, TOP_COL_W, TOP_LEFT_X, TOP_RIGHT_X, direct_edit_rect, override_edit_rect,
    pomo_btn_rect, trigger_rect,
};

/// 在滚动视口内局部重绘某个覆写输入框（启用态变化或焦点环切换时调用）。
pub(super) unsafe fn invalidate_pane_edit(id: i32) {
    let Some(rect) = focused_edit_rect(id) else {
        return;
    };
    let ctx = DEBUG_WIN
        .try_with(|s| {
            let g = s.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.ctrls.scroll_pane, w.dpi, w.scroll.scroll_pos))
        })
        .ok()
        .flatten();
    if let Some((pane, dpi, scroll_pos)) = ctx {
        unsafe {
            invalidate_content_rect(pane, scroll_pos, dpi, rect.x, rect.y, rect.w, rect.h, 4);
        }
    }
}

/// 绘制滚动视口背景：静态卡片底图命中离屏 DIB 缓存时仅对脏矩形按 `scroll_pos` 执行 `BitBlt`，
/// 聚焦输入框的强调环改为局部轻量叠加，切焦点不触发整页光栅化。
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
                w.scroll.scroll_pos,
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
                let spec = PaneCacheKey {
                    width: pw,
                    height: (scale_dpi(CONTENT_H_LOGICAL, dpi).max(1) as u32).max(ph),
                    dpi,
                    dark: theme::is_dark(),
                    ov_enabled_mask: ov_mask,
                };
                let key = spec.hash_key();
                let mut fallback_frame = None;
                if cached_key != Some(key)
                    && let Some(frame) = render_pane_frame(spec)
                {
                    if let Some(cache) = unsafe { OffscreenBgCache::from_frame(hdc, key, &frame) } {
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
                if let Some(frame) = fallback_frame {
                    unsafe { blit_frame(hdc, 0, -scroll_pos, &frame) };
                } else {
                    let _ = DEBUG_WIN.try_with(|s| {
                        if let Ok(g) = s.try_borrow()
                            && let Some(cache) = g.as_ref().and_then(|w| w.pane_cache.as_ref())
                            && cache.key == key
                        {
                            unsafe { cache.blit_dirty(hdc, pw, ph, ps.rcPaint, scroll_pos) };
                        }
                    });
                }
                if let Some(r) = focused_edit_rect(focused_id) {
                    let enabled = if (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32)
                        .contains(&focused_id)
                    {
                        let oi = (focused_id - ID_OV_EDIT_BASE) as usize;
                        (ov_mask & (1u16 << oi)) != 0
                    } else {
                        true
                    };
                    let t = theme::current();
                    unsafe {
                        paint_focus_ring_overlay(
                            hdc, dpi, scroll_pos, r.x, r.y, r.w, r.h, enabled, t,
                        );
                    }
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(pane, &ps);
    }
}

#[cfg(test)]
mod tests;
