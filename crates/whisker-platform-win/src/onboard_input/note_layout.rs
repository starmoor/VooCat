//! 第一幕「猫星寄出便签」紧凑悬浮条的布局几何与月龄解析工具。

use whisker_core::stats::{BREEDS, Breed, MAX_AGE_MONTHS, MIN_AGE_MONTHS};
use whisker_platform::onboard::age_months_to_tenths;

use super::call_layout::Rect2;

/// 第一幕 80% 磨砂真圆角紧凑便签条尺寸（逻辑像素）。
pub(super) const NOTE_W: i32 = 390;
pub(super) const NOTE_H: i32 = 72;

pub(super) const NOTE_TITLE: Rect2 = Rect2::new(14, 8, 220, 16);
pub(super) const NOTE_RANGE: Rect2 = Rect2::new(240, 8, 136, 16);

pub(super) const NOTE_BREED_BTN: Rect2 = Rect2::new(14, 30, 104, 30);
pub(super) const NOTE_AGE_INPUT: Rect2 = Rect2::new(126, 28, 72, 34);
pub(super) const NOTE_AGE_UNIT: Rect2 = Rect2::new(204, 30, 32, 30);
pub(super) const NOTE_SHUFFLE_BTN: Rect2 = Rect2::new(242, 30, 68, 30);
pub(super) const NOTE_CONFIRM_BTN: Rect2 = Rect2::new(316, 30, 60, 30);

/// 解析品种标识或标签为 `BREEDS` 下标，无法识别时回落 `0`。
pub(super) fn breed_index(breed: &str) -> usize {
    Breed::parse(breed)
        .and_then(|target| BREEDS.iter().position(|b| *b == target))
        .unwrap_or(0)
}

/// 组装品种下拉按钮展示文本（如 `"橘猫 ▾"`）。
pub(super) fn breed_button_label(label: &str, idx: usize) -> String {
    let trimmed = label.trim();
    let short = if trimmed.is_empty() {
        BREEDS.get(idx).copied().unwrap_or_default().short_label()
    } else {
        trimmed
    };
    format!("{short} ▾")
}

/// 将十分之一月格式化为紧凑输入框文本（整月不带 `.0`）。
pub(super) fn format_age_tenths(tenths: u16) -> String {
    let whole = tenths / 10;
    let frac = tenths % 10;
    if frac == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{frac}")
    }
}

/// 编辑过程中即时解析：仅在有限且严格落在 `[MIN_AGE_MONTHS, MAX_AGE_MONTHS]` 时返回 `Some`，
/// 避免用户键入 `"1"` 准备输入 `"18"` 时被提前改写。
pub(super) fn parse_age_tenths(raw: &str) -> Option<u16> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let val: f32 = text.parse().ok()?;
    if !val.is_finite() || !(MIN_AGE_MONTHS..=MAX_AGE_MONTHS).contains(&val) {
        return None;
    }
    Some(age_months_to_tenths(val))
}

/// 失焦或回车提交时解析：有限数值一律按 `sanitize_age` 夹紧，空串或非数字返回 `None`。
pub(super) fn parse_age_tenths_clamped(raw: &str) -> Option<u16> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let val: f32 = text.parse().ok()?;
    val.is_finite().then(|| age_months_to_tenths(val))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Rect2, b: Rect2) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn note_bar_layout_fits_without_overlap() {
        let items = [
            NOTE_TITLE,
            NOTE_RANGE,
            NOTE_BREED_BTN,
            NOTE_AGE_INPUT,
            NOTE_AGE_UNIT,
            NOTE_SHUFFLE_BTN,
            NOTE_CONFIRM_BTN,
        ];
        for r in items {
            assert!(r.x >= 0 && r.y >= 0);
            assert!(r.x + r.w <= NOTE_W - 10);
            assert!(r.y + r.h <= NOTE_H - 8);
        }
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                assert!(!overlaps(items[i], items[j]), "overlap {i} vs {j}");
            }
        }
        let inner = NOTE_AGE_INPUT.edit_inner();
        assert!(inner.w >= 48 && inner.h >= 18);
    }

    #[test]
    fn age_parse_and_format_behave_as_expected() {
        assert_eq!(format_age_tenths(120), "12");
        assert_eq!(format_age_tenths(185), "18.5");
        assert_eq!(parse_age_tenths("18"), Some(180));
        assert_eq!(parse_age_tenths("18.5"), Some(185));
        assert_eq!(parse_age_tenths("1"), None);
        assert_eq!(parse_age_tenths("999"), None);
        assert_eq!(parse_age_tenths(""), None);
        assert_eq!(parse_age_tenths("NaN"), None);
        assert_eq!(parse_age_tenths_clamped("1"), Some(20));
        assert_eq!(parse_age_tenths_clamped("999"), Some(3600));
        assert_eq!(parse_age_tenths_clamped("abc"), None);
    }
}
