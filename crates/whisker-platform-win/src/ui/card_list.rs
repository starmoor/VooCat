//! 共享自绘卡片行列表：圆角卡片项（主标题、副标题、悬停/选中态、可选内联开关与操作热区）、滚动裁剪与命中测试。

use whisker_render::{
    canvas::Canvas,
    ui::{
        Theme, UiRect,
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
};

/// 卡片列表单行数据模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardItem {
    pub title: String,
    pub subtitle: String,
    /// 可选右侧内联胶囊开关状态（`None` 表示不渲染开关）。
    pub toggle_on: Option<bool>,
    /// 可选右侧紧凑操作按钮文案（例如 `"删除"`、`"编辑"`）。
    pub action_label: Option<String>,
}

/// 卡片列表整体几何规格（逻辑像素）。
#[derive(Debug, Clone, Copy)]
pub struct CardListSpec {
    pub rect: UiRect,
    pub row_h: f32,
    pub gap: f32,
    pub radius: f32,
}

/// 卡片行命中区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardHit {
    Body(usize),
    Toggle(usize),
    Action(usize),
}

/// 卡片列表交互状态（选中项、悬停热区与纵向滚动偏移）。
#[derive(Debug, Default, Clone, Copy)]
pub struct CardListState {
    pub selected: Option<usize>,
    pub hovered: Option<CardHit>,
    pub scroll_y: f32,
}

/// 单行供 `DrawThemeTextEx` 叠加 ClearType 文字的逻辑矩形。
#[derive(Debug, Clone, Copy)]
pub struct CardRowText {
    pub index: usize,
    pub title_rect: UiRect,
    pub subtitle_rect: UiRect,
    pub action_rect: Option<UiRect>,
}

const TOGGLE_W: f32 = 34.0;
const TOGGLE_H: f32 = 20.0;
const ACTION_W: f32 = 44.0;
const ACTION_H: f32 = 22.0;
const PAD_X: f32 = 12.0;
const GAP_CTRL: f32 = 8.0;

impl CardListSpec {
    /// 计算列表内容总高度（逻辑像素）。
    pub fn content_height(&self, count: usize) -> f32 {
        if count == 0 {
            return 0.0;
        }
        count as f32 * self.row_h + (count - 1) as f32 * self.gap
    }

    /// 计算最大允许滚动偏移（无溢出时返回 `0.0`）。
    pub fn max_scroll(&self, count: usize) -> f32 {
        (self.content_height(count) - self.rect.h).max(0.0)
    }

    /// 计算第 `idx` 行在当前 `scroll_y` 下的逻辑矩形（未做可见性裁剪）。
    pub fn row_rect(&self, idx: usize, scroll_y: f32) -> UiRect {
        let y = self.rect.y + idx as f32 * (self.row_h + self.gap) - scroll_y;
        UiRect::new(self.rect.x, y, self.rect.w, self.row_h)
    }

    /// 返回第 `idx` 行内联开关与操作按钮的逻辑矩形（若该行配置了对应元素）。
    pub fn item_control_rects(
        &self,
        row: UiRect,
        item: &CardItem,
    ) -> (Option<UiRect>, Option<UiRect>) {
        let mut right = row.right() - PAD_X;
        let action_rect = item.action_label.as_ref().map(|_| {
            let x = right - ACTION_W;
            right = x - GAP_CTRL;
            UiRect::new(x, row.y + (row.h - ACTION_H) * 0.5, ACTION_W, ACTION_H)
        });
        let toggle_rect = item.toggle_on.map(|_| {
            let x = right - TOGGLE_W;
            UiRect::new(x, row.y + (row.h - TOGGLE_H) * 0.5, TOGGLE_W, TOGGLE_H)
        });
        (toggle_rect, action_rect)
    }
}

impl CardListState {
    /// 将滚动偏移钳制在 `[0, max_scroll]` 合法范围内。
    pub fn clamp_scroll(&mut self, spec: &CardListSpec, count: usize) {
        let max = spec.max_scroll(count);
        if !self.scroll_y.is_finite() {
            self.scroll_y = 0.0;
        }
        self.scroll_y = self.scroll_y.clamp(0.0, max);
    }

    /// 根据逻辑坐标执行命中测试，严格限制在列表视口矩形内。
    pub fn hit_test(
        &self,
        spec: &CardListSpec,
        items: &[CardItem],
        lx: f32,
        ly: f32,
    ) -> Option<CardHit> {
        if !contains(spec.rect, lx, ly) {
            return None;
        }
        for (idx, item) in items.iter().enumerate() {
            let row = spec.row_rect(idx, self.scroll_y);
            if !contains(row, lx, ly) {
                continue;
            }
            let (toggle_r, action_r) = spec.item_control_rects(row, item);
            if let Some(ar) = action_r
                && contains(ar, lx, ly)
            {
                return Some(CardHit::Action(idx));
            }
            if let Some(tr) = toggle_r
                && contains(tr, lx, ly)
            {
                return Some(CardHit::Toggle(idx));
            }
            return Some(CardHit::Body(idx));
        }
        None
    }
}

/// 在 `cv` 上绘制所有完全或部分位于视口内的卡片行，并返回对应 ClearType 文字绘制矩形。
pub fn render_card_list(
    cv: &mut Canvas,
    spec: &CardListSpec,
    items: &[CardItem],
    state: &CardListState,
    theme: &Theme,
) -> Vec<CardRowText> {
    let mut out = Vec::new();
    let vp_top = spec.rect.y;
    let vp_bottom = spec.rect.bottom();
    for (idx, item) in items.iter().enumerate() {
        let row = spec.row_rect(idx, state.scroll_y);
        if row.bottom() <= vp_top || row.y >= vp_bottom {
            continue;
        }
        let is_selected = state.selected == Some(idx);
        let is_hovered = matches!(state.hovered, Some(CardHit::Body(i) | CardHit::Toggle(i) | CardHit::Action(i)) if i == idx);
        let fill = if is_selected {
            if theme.is_dark() {
                [theme.accent[0], theme.accent[1], theme.accent[2], 46]
            } else {
                [theme.accent[0], theme.accent[1], theme.accent[2], 26]
            }
        } else if is_hovered {
            if theme.is_dark() {
                [255, 255, 255, 18]
            } else {
                [0, 0, 0, 10]
            }
        } else {
            theme.card_bg
        };
        let border = if is_selected {
            theme.accent
        } else {
            theme.card_border
        };
        draw_rounded_fill(cv, row, spec.radius, fill);
        draw_rounded_stroke(cv, row, spec.radius, 1.0, border);

        let (toggle_r, action_r) = spec.item_control_rects(row, item);
        if let (Some(tr), Some(on)) = (toggle_r, item.toggle_on) {
            draw_mini_toggle(cv, tr, on, theme);
        }
        if let Some(ar) = action_r {
            let act_hover = state.hovered == Some(CardHit::Action(idx));
            let act_fill = if act_hover {
                if theme.is_dark() {
                    [255, 255, 255, 34]
                } else {
                    [0, 0, 0, 18]
                }
            } else if theme.is_dark() {
                [255, 255, 255, 16]
            } else {
                [0, 0, 0, 9]
            };
            draw_rounded_fill(cv, ar, 6.0, act_fill);
        }

        let text_right = toggle_r
            .or(action_r)
            .map_or(row.right() - PAD_X, |r| r.x - GAP_CTRL);
        let text_w = (text_right - (row.x + PAD_X)).max(0.0);
        let has_sub = !item.subtitle.is_empty();
        let (title_rect, subtitle_rect) = if has_sub {
            (
                UiRect::new(row.x + PAD_X, row.y + 7.0, text_w, 20.0),
                UiRect::new(row.x + PAD_X, row.y + 27.0, text_w, 16.0),
            )
        } else {
            (
                UiRect::new(row.x + PAD_X, row.y + (row.h - 20.0) * 0.5, text_w, 20.0),
                UiRect::new(row.x + PAD_X, row.y + row.h, 0.0, 0.0),
            )
        };
        out.push(CardRowText {
            index: idx,
            title_rect,
            subtitle_rect,
            action_rect: action_r,
        });
    }
    out
}

fn draw_mini_toggle(cv: &mut Canvas, r: UiRect, on: bool, theme: &Theme) {
    let track = if on {
        theme.accent
    } else if theme.is_dark() {
        [98, 98, 104, 255]
    } else {
        [205, 205, 211, 255]
    };
    draw_rounded_fill(cv, r, r.h * 0.5, track);
    let knob = r.h - 4.0;
    let kx = if on {
        r.right() - knob - 2.0
    } else {
        r.x + 2.0
    };
    draw_rounded_fill(
        cv,
        UiRect::new(kx, r.y + 2.0, knob, knob),
        knob * 0.5,
        [255, 255, 255, 255],
    );
}

fn contains(r: UiRect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_items() -> Vec<CardItem> {
        vec![
            CardItem {
                title: "喝一口温水".into(),
                subtitle: "每 45 分钟 · 09:00-18:00".into(),
                toggle_on: Some(true),
                action_label: Some("删".into()),
            },
            CardItem {
                title: "站起来伸展".into(),
                subtitle: "每天 15:00".into(),
                toggle_on: Some(false),
                action_label: None,
            },
            CardItem {
                title: "护眼远眺".into(),
                subtitle: String::new(),
                toggle_on: None,
                action_label: Some("删".into()),
            },
        ]
    }

    #[test]
    fn card_list_scroll_clamp_and_hit_testing() {
        let spec = CardListSpec {
            rect: UiRect::new(10.0, 20.0, 300.0, 100.0),
            row_h: 48.0,
            gap: 8.0,
            radius: 10.0,
        };
        let items = sample_items();
        let mut state = CardListState {
            selected: None,
            hovered: None,
            scroll_y: 999.0,
        };
        state.clamp_scroll(&spec, items.len());
        // 3 * 48 + 2 * 8 = 160, max_scroll = 60
        assert!((state.scroll_y - 60.0).abs() < 0.01);

        state.scroll_y = 0.0;
        let row0 = spec.row_rect(0, 0.0);
        let (tog0, act0) = spec.item_control_rects(row0, &items[0]);
        let tog0 = tog0.unwrap();
        let act0 = act0.unwrap();
        assert!(tog0.right() < act0.x);
        assert_eq!(
            state.hit_test(&spec, &items, row0.x + 20.0, row0.y + 10.0),
            Some(CardHit::Body(0))
        );
        assert_eq!(
            state.hit_test(&spec, &items, tog0.x + 4.0, tog0.y + 4.0),
            Some(CardHit::Toggle(0))
        );
        assert_eq!(
            state.hit_test(&spec, &items, act0.x + 4.0, act0.y + 4.0),
            Some(CardHit::Action(0))
        );
        // 视口外坐标不应命中
        assert_eq!(state.hit_test(&spec, &items, row0.x + 20.0, 160.0), None);
    }

    #[test]
    fn card_list_renders_visible_rows_only() {
        let spec = CardListSpec {
            rect: UiRect::new(10.0, 20.0, 300.0, 100.0),
            row_h: 48.0,
            gap: 8.0,
            radius: 10.0,
        };
        let items = sample_items();
        let state = CardListState {
            selected: Some(0),
            hovered: Some(CardHit::Action(0)),
            scroll_y: 0.0,
        };
        let mut cv = Canvas::new_pixels(320, 140, 1.0).unwrap();
        let rendered = render_card_list(&mut cv, &spec, &items, &state, Theme::sequoia(false));
        assert_eq!(rendered.len(), 2);
        assert_eq!(rendered[0].index, 0);
        assert_eq!(rendered[1].index, 1);
    }
}
