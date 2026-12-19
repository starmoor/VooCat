//! 模型候选下拉弹窗几何限高与翻转布局单元测试。

use super::*;

#[test]
fn popup_rect_caps_height_and_flips_above_when_bottom_is_tight() {
    let work = RECT {
        left: 0,
        top: 0,
        right: 1280,
        bottom: 720,
    };
    let top_anchor = RECT {
        left: 100,
        top: 100,
        right: 360,
        bottom: 130,
    };
    let (_, y, pw, ph, _, _) = compute_popup_rect(top_anchor, work, 50, 96);
    assert_eq!(pw, 260);
    assert_eq!(ph, 24 * MAX_VISIBLE_ROWS as i32 + 4);
    assert_eq!(y, 132);

    let bottom_anchor = RECT {
        left: 100,
        top: 660,
        right: 300,
        bottom: 690,
    };
    let (_, y2, pw2, ph2, _, _) = compute_popup_rect(bottom_anchor, work, 3, 96);
    assert_eq!(pw2, 220);
    assert_eq!(ph2, 24 * 3 + 4);
    assert_eq!(y2, 660 - 2 - ph2);
}
