//! 弹出菜单单行标签清洗与省略号二分裁切辅助。

use crate::text::{self, Font};

/// 将菜单项标签折叠为单行，超出 `max_w` 时按字符边界二分裁切并追加 `…`。
pub(in crate::ui) fn fit_single_line(
    font: &Font,
    size: f32,
    label: &str,
    max_w: f32,
) -> text::Layout {
    let clean: String = label
        .chars()
        .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c })
        .collect();
    let full = text::layout(font, size, &clean, f32::INFINITY);
    if clean.is_empty() {
        return full;
    }
    let max_w = if max_w.is_nan() || max_w < 0.0 {
        0.0
    } else {
        max_w
    };
    if full.width <= max_w && full.lines.len() <= 1 {
        return full;
    }
    let chars: Vec<char> = clean.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let cand: String = chars[..mid]
            .iter()
            .copied()
            .chain(std::iter::once('…'))
            .collect();
        if text::layout(font, size, &cand, f32::INFINITY).width <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let out: String = chars[..lo]
        .iter()
        .copied()
        .chain(std::iter::once('…'))
        .collect();
    let mut lay = text::layout(font, size, &out, f32::INFINITY);
    lay.lines.truncate(1);
    lay
}
