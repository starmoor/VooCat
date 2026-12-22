//! 共享圆角胶囊选择组：支持单选（如 `25/5`、`50/10`）与多选（如 `一 二 三 四 五 六 日`），含布局求解、命中测试与渲染。

use whisker_render::{
    canvas::Canvas,
    ui::{
        Theme, UiRect,
        primitives::{draw_rounded_fill, draw_rounded_stroke},
    },
};

/// 胶囊选择组模式：单选索引或多选布尔列表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PillMode {
    Single(usize),
    Multi(Vec<bool>),
}

impl PillMode {
    /// 判断第 `idx` 项当前是否处于选中态。
    pub fn is_selected(&self, idx: usize) -> bool {
        match self {
            Self::Single(active) => *active == idx,
            Self::Multi(flags) => flags.get(idx).copied().unwrap_or(false),
        }
    }

    /// 切换第 `idx` 项的选中状态，返回状态是否发生改变。
    pub fn toggle(&mut self, idx: usize) -> bool {
        match self {
            Self::Single(active) => {
                if *active == idx {
                    false
                } else {
                    *active = idx;
                    true
                }
            }
            Self::Multi(flags) => {
                let Some(slot) = flags.get_mut(idx) else {
                    return false;
                };
                *slot = !*slot;
                true
            }
        }
    }
}

/// 胶囊选择组布局参数（逻辑像素）。
#[derive(Debug, Clone, Copy)]
pub struct PillGroupSpec {
    pub rect: UiRect,
    pub gap: f32,
    pub radius: f32,
}

/// 单个胶囊对应的 ClearType 文字矩形与视觉态。
#[derive(Debug, Clone, Copy)]
pub struct PillLabelRect<'a> {
    pub index: usize,
    pub rect: UiRect,
    pub label: &'a str,
    pub selected: bool,
}

/// 等宽均分计算每个胶囊的逻辑矩形。
pub fn layout_pills(spec: &PillGroupSpec, count: usize) -> Vec<UiRect> {
    if count == 0 || spec.rect.w <= 0.0 || spec.rect.h <= 0.0 {
        return Vec::new();
    }
    let total_gap = spec.gap * count.saturating_sub(1) as f32;
    let pill_w = ((spec.rect.w - total_gap) / count as f32).max(0.0);
    (0..count)
        .map(|i| {
            let x = spec.rect.x + i as f32 * (pill_w + spec.gap);
            UiRect::new(x, spec.rect.y, pill_w, spec.rect.h)
        })
        .collect()
}

/// 根据逻辑坐标检测命中哪个胶囊索引。
pub fn hit_test(spec: &PillGroupSpec, count: usize, lx: f32, ly: f32) -> Option<usize> {
    layout_pills(spec, count)
        .into_iter()
        .position(|r| lx >= r.x && lx < r.right() && ly >= r.y && ly < r.bottom())
}

/// 在 `cv` 上绘制全部圆角胶囊，并返回供 `DrawThemeTextEx` 叠加文字的矩形信息。
pub fn render_pill_group<'a>(
    cv: &mut Canvas,
    spec: &PillGroupSpec,
    labels: &[&'a str],
    mode: &PillMode,
    hovered: Option<usize>,
    theme: &Theme,
) -> Vec<PillLabelRect<'a>> {
    let rects = layout_pills(spec, labels.len());
    let mut out = Vec::with_capacity(rects.len());
    for (idx, (&label, rect)) in labels.iter().zip(rects.into_iter()).enumerate() {
        let selected = mode.is_selected(idx);
        let is_hover = hovered == Some(idx);
        if selected {
            draw_rounded_fill(cv, rect, spec.radius, theme.accent);
        } else {
            let fill = if is_hover {
                if theme.is_dark() {
                    [255, 255, 255, 28]
                } else {
                    [0, 0, 0, 16]
                }
            } else if theme.is_dark() {
                [255, 255, 255, 14]
            } else {
                [0, 0, 0, 8]
            };
            draw_rounded_fill(cv, rect, spec.radius, fill);
            draw_rounded_stroke(cv, rect, spec.radius, 1.0, theme.card_border);
        }
        out.push(PillLabelRect {
            index: idx,
            rect,
            label,
            selected,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_group_single_and_multi_modes() {
        let mut single = PillMode::Single(0);
        assert!(single.is_selected(0));
        assert!(!single.toggle(0));
        assert!(single.toggle(2));
        assert!(single.is_selected(2));
        assert!(!single.is_selected(0));

        let mut multi = PillMode::Multi(vec![true, false, false, false, false, false, false]);
        assert!(multi.is_selected(0));
        assert!(multi.toggle(4));
        assert!(multi.is_selected(4));
        assert!(multi.toggle(0));
        assert!(!multi.is_selected(0));
        assert!(!multi.toggle(9));
    }

    #[test]
    fn pill_group_layout_and_hit_test_fit_bounds() {
        let spec = PillGroupSpec {
            rect: UiRect::new(16.0, 20.0, 240.0, 28.0),
            gap: 6.0,
            radius: 14.0,
        };
        let pills = layout_pills(&spec, 4);
        assert_eq!(pills.len(), 4);
        assert!((pills[0].x - 16.0).abs() < 0.01);
        assert!((pills[3].right() - 256.0).abs() < 0.01);
        assert_eq!(hit_test(&spec, 4, pills[1].x + 2.0, 30.0), Some(1));
        assert_eq!(hit_test(&spec, 4, pills[1].right() + 1.0, 30.0), None);

        let mut cv = Canvas::new_pixels(280, 64, 1.0).unwrap();
        let out = render_pill_group(
            &mut cv,
            &spec,
            &["25/5", "50/10", "15/3", "自定义"],
            &PillMode::Single(1),
            Some(2),
            Theme::sequoia(true),
        );
        assert_eq!(out.len(), 4);
        assert!(out[1].selected);
        assert!(!out[0].selected);
    }
}
