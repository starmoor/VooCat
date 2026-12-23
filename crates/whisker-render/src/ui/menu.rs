//! macOS 15 风格自绘弹出菜单：排版、命中测试、屏幕工作区防溢出定位与逐像素 alpha 渲染。
//!
//! 子模块导航：外观参数与菜单项解析 `types`、单行文案截断 `text_fit`、高斯模糊背板 `backdrop`、逐像素渲染 `render`。

mod backdrop;
mod render;
mod text_fit;
mod types;

pub use backdrop::blur_backdrop;
pub use render::{MenuRender, render_menu};
pub(super) use text_fit::fit_single_line;
pub use types::{MenuItem, MenuStyle, MenuTree, parse_items, parse_menu_tree, parse_single_item};

use crate::text::{self, Font};

use super::{SEQUOIA, UiRect, safe_scale};

/// 投影留白（逻辑像素），确保外扩柔和投影不被分层窗口裁切。
pub const SHADOW_PAD_X: f32 = 16.0;
pub const SHADOW_PAD_TOP: f32 = 10.0;
pub const SHADOW_PAD_BOTTOM: f32 = 22.0;

/// 默认菜单底板不透明度（`204/255`，80%）。
pub const DEFAULT_BG_ALPHA: u8 = SEQUOIA.menu_bg[3];
/// 默认菜单逻辑字号与允许调节区间。
pub const DEFAULT_FONT_SIZE: f32 = 17.0;
pub const MIN_FONT_SIZE: f32 = 10.0;
pub const MAX_FONT_SIZE: f32 = 22.0;
/// 默认行高与字号比例及安全区间（供高 ascent 字体收紧上下留白）。
pub const DEFAULT_ITEM_H_RATIO: f32 = 1.46;
pub const MIN_ITEM_H_RATIO: f32 = 1.22;
pub const MAX_ITEM_H_RATIO: f32 = 1.80;

const PANEL_INSET_X: f32 = 5.0;
const PANEL_INSET_Y: f32 = 5.0;
const BASE_CHECK_COL_W: f32 = 18.0;
const BASE_CHECK_SIZE: f32 = 8.2;
const TEXT_PAD_L: f32 = 10.0;
const TEXT_PAD_R: f32 = 18.0;
const MIN_PANEL_W: f32 = 164.0;
const MAX_PANEL_W: f32 = 340.0;

/// 弹出菜单逻辑排版结果。
#[derive(Debug, Clone, PartialEq)]
pub struct MenuLayout {
    pub canvas_w: f32,
    pub canvas_h: f32,
    pub panel: UiRect,
    pub item_rects: Vec<Option<UiRect>>,
    /// 所有非分隔项（含禁用项）的绘制矩形，用于渲染文案；命中测试仍只看 `item_rects`。
    pub row_rects: Vec<Option<UiRect>>,
    pub separator_ys: Vec<f32>,
    pub has_check_col: bool,
    pub font_size: f32,
    pub item_h: f32,
    pub check_col_w: f32,
    pub check_size: f32,
    pub max_panel_w: f32,
}

impl MenuLayout {
    /// 按默认字号（17.0）与给定字体计算逻辑尺寸与命中矩形。
    pub fn compute(items: &[MenuItem<'_>], font: &Font) -> Self {
        Self::compute_with_style(items, font, MenuStyle::default())
    }

    /// 按指定字体与 `MenuStyle` 计算逻辑尺寸：行高与分隔线高度随字号等比联动，
    /// 并在超长文案下自动扩展安全宽度避免截断。
    pub fn compute_with_style(items: &[MenuItem<'_>], font: &Font, style: MenuStyle) -> Self {
        Self::compute_with_min_width(items, font, style, MIN_PANEL_W)
    }

    /// 按指定最小面板逻辑宽度计算菜单尺寸（供下拉选择框弹出列表对齐触发器宽度）。
    pub fn compute_with_min_width(
        items: &[MenuItem<'_>],
        font: &Font,
        style: MenuStyle,
        min_panel_w: f32,
    ) -> Self {
        let st = style.sanitized();
        let item_h = (st.font_size * st.item_h_ratio).round().clamp(18.0, 32.0);
        let sep_h = (item_h * 0.41).round().clamp(7.0, 12.0);
        let check_col_w = BASE_CHECK_COL_W;
        let check_size = BASE_CHECK_SIZE;
        let safe_min = if min_panel_w.is_finite() {
            min_panel_w.clamp(80.0, 4096.0)
        } else {
            MIN_PANEL_W
        };
        let max_panel_w = MAX_PANEL_W.max(safe_min);
        let min_w = safe_min;

        let has_check_col = items.iter().any(|it| it.checked);
        let left_lead = if has_check_col {
            PANEL_INSET_X + check_col_w + 4.0
        } else {
            PANEL_INSET_X + TEXT_PAD_L
        };
        let mut base_text_w: f32 = 0.0;
        let mut actual_text_w: f32 = 0.0;
        for it in items {
            if !it.separator {
                let base_lay = text::layout(font, DEFAULT_FONT_SIZE, it.label, max_panel_w);
                base_text_w = base_text_w.max(base_lay.width);
                let cur_lay = text::layout(font, st.font_size, it.label, max_panel_w);
                actual_text_w = actual_text_w.max(cur_lay.width);
            }
        }
        let base_w =
            (left_lead + base_text_w.ceil() + TEXT_PAD_R + PANEL_INSET_X).clamp(min_w, max_panel_w);
        let needed_w = left_lead + actual_text_w.ceil() + TEXT_PAD_R + PANEL_INSET_X;
        let panel_w = base_w.max(needed_w).clamp(min_w, max_panel_w);

        let mut y = SHADOW_PAD_TOP + PANEL_INSET_Y;
        let mut item_rects = Vec::with_capacity(items.len());
        let mut row_rects = Vec::with_capacity(items.len());
        let mut separator_ys = Vec::new();
        for it in items {
            if it.separator {
                separator_ys.push(y + sep_h * 0.5);
                item_rects.push(None);
                row_rects.push(None);
                y += sep_h;
            } else {
                let r = UiRect::new(
                    SHADOW_PAD_X + PANEL_INSET_X,
                    y,
                    panel_w - PANEL_INSET_X * 2.0,
                    item_h,
                );
                row_rects.push(Some(r));
                item_rects.push(it.enabled.then_some(r));
                y += item_h;
            }
        }
        let panel_h = (y + PANEL_INSET_Y - SHADOW_PAD_TOP).max(PANEL_INSET_Y * 2.0 + 4.0);
        let panel = UiRect::new(SHADOW_PAD_X, SHADOW_PAD_TOP, panel_w, panel_h);
        Self {
            canvas_w: panel_w + SHADOW_PAD_X * 2.0,
            canvas_h: panel_h + SHADOW_PAD_TOP + SHADOW_PAD_BOTTOM,
            panel,
            item_rects,
            row_rects,
            separator_ys,
            has_check_col,
            font_size: st.font_size,
            item_h,
            check_col_w,
            check_size,
            max_panel_w,
        }
    }

    /// 精确物理像素尺寸。
    pub fn pixel_size(&self, scale: f32) -> (u32, u32) {
        let s = safe_scale(scale);
        (
            (self.canvas_w * s).ceil().max(1.0) as u32,
            (self.canvas_h * s).ceil().max(1.0) as u32,
        )
    }

    /// 命中测试（输入为相对整个画布左上角的逻辑像素坐标）。
    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<usize> {
        self.item_rects
            .iter()
            .position(|rect| rect.is_some_and(|r| r.contains(lx, ly)))
    }

    /// 第一个可选菜单项下标。
    pub fn first_enabled(&self) -> Option<usize> {
        self.item_rects.iter().position(Option::is_some)
    }

    /// 最后一个可选菜单项下标。
    pub fn last_enabled(&self) -> Option<usize> {
        self.item_rects.iter().rposition(Option::is_some)
    }

    /// 键盘上下步进选中项，自动跳过分隔线并循环回绕。
    pub fn step_enabled(&self, current: Option<usize>, delta: i32) -> Option<usize> {
        let enabled: Vec<usize> = self
            .item_rects
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.map(|_| i))
            .collect();
        if enabled.is_empty() {
            return None;
        }
        match current.and_then(|cur| enabled.iter().position(|&i| i == cur)) {
            None => {
                if delta >= 0 {
                    enabled.first().copied()
                } else {
                    enabled.last().copied()
                }
            }
            Some(pos) => {
                let len = enabled.len() as isize;
                let next = (pos as isize + delta as isize).rem_euclid(len) as usize;
                enabled.get(next).copied()
            }
        }
    }

    /// 计算画布左上角在虚拟屏幕上的物理坐标，使可见菜单主体贴近光标且不越出目标显示器工作区。
    /// `work` 为 `[left, top, right, bottom]`（物理像素）。
    pub fn place_in_work_area(
        &self,
        cursor_x: i32,
        cursor_y: i32,
        work: [i32; 4],
        scale: f32,
    ) -> (i32, i32) {
        let s = safe_scale(scale);
        let pad_l = (self.panel.x * s).round() as i32;
        let pad_t = (self.panel.y * s).round() as i32;
        let panel_w = (self.panel.w * s).ceil() as i32;
        let panel_h = (self.panel.h * s).ceil() as i32;
        let edge = (4.0 * s).round() as i32;
        let gap = (2.0 * s).round() as i32;
        let [wl, wt, wr, wb] = work;

        let min_px = wl.saturating_add(edge);
        let max_px = wr.saturating_sub(edge).saturating_sub(panel_w).max(min_px);
        let mut px = cursor_x.saturating_add(gap);
        if px.saturating_add(panel_w) > wr.saturating_sub(edge) {
            px = cursor_x.saturating_sub(panel_w).saturating_sub(gap);
        }
        px = px.clamp(min_px, max_px);

        let min_py = wt.saturating_add(edge);
        let max_py = wb.saturating_sub(edge).saturating_sub(panel_h).max(min_py);
        let mut py = cursor_y.saturating_add(gap);
        if py.saturating_add(panel_h) > wb.saturating_sub(edge) {
            py = cursor_y.saturating_sub(panel_h).saturating_sub(gap);
        }
        py = py.clamp(min_py, max_py);

        (px.saturating_sub(pad_l), py.saturating_sub(pad_t))
    }

    /// 计算二级子菜单画布左上角在屏幕上的物理坐标：优先贴在父面板右侧，越界时自动翻到左侧。
    /// `parent_panel_screen` 为父菜单可见面板的 `[left, top, right, bottom]`（物理像素）。
    pub fn place_submenu(
        &self,
        parent_panel_screen: [i32; 4],
        parent_row_top_screen: i32,
        work: [i32; 4],
        scale: f32,
    ) -> (i32, i32) {
        let s = safe_scale(scale);
        let pad_l = (self.panel.x * s).round() as i32;
        let pad_t = (self.panel.y * s).round() as i32;
        let panel_w = (self.panel.w * s).ceil() as i32;
        let panel_h = (self.panel.h * s).ceil() as i32;
        let inset_y = (PANEL_INSET_Y * s).round() as i32;
        let overlap = (4.0 * s).round() as i32;
        let edge = (4.0 * s).round() as i32;
        let [wl, wt, wr, wb] = work;
        let [pl, _, pr, _] = parent_panel_screen;

        let min_px = wl.saturating_add(edge);
        let max_px = wr.saturating_sub(edge).saturating_sub(panel_w).max(min_px);
        let mut px = pr.saturating_sub(overlap);
        if px.saturating_add(panel_w) > wr.saturating_sub(edge) {
            px = pl.saturating_sub(panel_w).saturating_add(overlap);
        }
        px = px.clamp(min_px, max_px);

        let min_py = wt.saturating_add(edge);
        let max_py = wb.saturating_sub(edge).saturating_sub(panel_h).max(min_py);
        let py = parent_row_top_screen
            .saturating_sub(inset_y)
            .clamp(min_py, max_py);

        (px.saturating_sub(pad_l), py.saturating_sub(pad_t))
    }

    /// 计算下拉框弹出列表的画布左上角物理坐标：左缘对齐触发器，优先贴于触发器下方 4px，空间不足时自动翻到上方。
    pub fn place_below_anchor(&self, anchor: [i32; 4], work: [i32; 4], scale: f32) -> (i32, i32) {
        let s = safe_scale(scale);
        let pad_l = (self.panel.x * s).round() as i32;
        let pad_t = (self.panel.y * s).round() as i32;
        let panel_w = (self.panel.w * s).ceil() as i32;
        let panel_h = (self.panel.h * s).ceil() as i32;
        let edge = (4.0 * s).round() as i32;
        let gap = (4.0 * s).round() as i32;
        let [wl, wt, wr, wb] = work;
        let [al, at, _, ab] = anchor;

        let min_px = wl.saturating_add(edge);
        let max_px = wr.saturating_sub(edge).saturating_sub(panel_w).max(min_px);
        let px = al.clamp(min_px, max_px);

        let min_py = wt.saturating_add(edge);
        let max_py = wb.saturating_sub(edge).saturating_sub(panel_h).max(min_py);
        let mut py = ab.saturating_add(gap);
        if py.saturating_add(panel_h) > wb.saturating_sub(edge) {
            py = at.saturating_sub(panel_h).saturating_sub(gap);
        }
        let py = py.clamp(min_py, max_py);

        (px.saturating_sub(pad_l), py.saturating_sub(pad_t))
    }
}
