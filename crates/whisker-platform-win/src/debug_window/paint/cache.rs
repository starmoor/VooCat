//! 调试窗口滚动视口静态背景光栅化与缓存键构造（复用 `ui::scroll_pane::OffscreenBgCache`）。

use whisker_render::{
    frame::Frame,
    ui::{InputSpec, PanelSurface, controls::render_panel_bg},
};

use super::{
    ID_DIRECT_EDIT_BASE, ID_OV_EDIT_BASE, LRect, NUM_DIRECT, NUM_OVERRIDE, PANE_CARDS,
    PANE_DIVIDERS, direct_edit_rect, override_edit_rect,
};
use crate::ui::{dpi_scale, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PaneCacheKey {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) dpi: i32,
    pub(super) dark: bool,
    pub(super) ov_enabled_mask: u16,
}

impl PaneCacheKey {
    pub(super) fn hash_key(self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mix(&mut h, u64::from(self.width));
        mix(&mut h, u64::from(self.height));
        mix(&mut h, self.dpi as u64);
        mix(&mut h, u64::from(self.dark));
        mix(&mut h, u64::from(self.ov_enabled_mask));
        h
    }
}

/// 返回指定滚动视口内输入框的逻辑外框，供局部焦点环叠加与失效区域复用。
pub(super) fn focused_edit_rect(id: i32) -> Option<LRect> {
    if (ID_DIRECT_EDIT_BASE..ID_DIRECT_EDIT_BASE + NUM_DIRECT as i32).contains(&id) {
        Some(direct_edit_rect((id - ID_DIRECT_EDIT_BASE) as usize))
    } else if (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id) {
        Some(override_edit_rect((id - ID_OV_EDIT_BASE) as usize))
    } else {
        super::super::cli_bar::cli_edit_rect(id)
            .or_else(|| super::super::bio_card::bio_edit_rect(id))
    }
}

pub(super) fn render_pane_frame(key: PaneCacheKey) -> Option<Frame> {
    let cli_edits = super::super::cli_bar::CLI_EDIT_RECTS;
    let bio_edits = super::super::bio_card::bio_all_input_rects();
    let mut inputs =
        Vec::with_capacity(NUM_DIRECT + NUM_OVERRIDE + cli_edits.len() + bio_edits.len());
    for i in 0..NUM_DIRECT {
        let r = direct_edit_rect(i);
        inputs.push(InputSpec::new(
            r.x as f32, r.y as f32, r.w as f32, r.h as f32, false, true,
        ));
    }
    for oi in 0..NUM_OVERRIDE {
        let r = override_edit_rect(oi);
        let enabled = (key.ov_enabled_mask & (1u16 << oi)) != 0;
        inputs.push(InputSpec::new(
            r.x as f32, r.y as f32, r.w as f32, r.h as f32, false, enabled,
        ));
    }
    for (_, r) in cli_edits {
        inputs.push(InputSpec::new(
            r.x as f32, r.y as f32, r.w as f32, r.h as f32, false, true,
        ));
    }
    for r in bio_edits {
        inputs.push(InputSpec::new(
            r.x as f32, r.y as f32, r.w as f32, r.h as f32, false, true,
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
