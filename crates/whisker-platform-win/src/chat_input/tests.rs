//! 快捷聊天栏布局与圆角内缩几何单元测试。

use super::*;

fn overlaps(a: Rect2, b: Rect2) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

#[test]
fn chat_layout_fits_and_clears_rounded_input_corners() {
    assert!(!overlaps(CHAT_INPUT, SEND_BTN));
    assert!(!overlaps(CHAT_INPUT, HINT_RECT));
    assert!(!overlaps(SEND_BTN, HINT_RECT));
    const {
        assert!(SEND_BTN.0 + SEND_BTN.2 <= CLIENT_W - 14);
        assert!(HINT_RECT.1 + HINT_RECT.3 <= CLIENT_H - 6);
    }
    let inner = CHAT_INPUT.edit_inner();
    assert!(inner.0 - CHAT_INPUT.0 >= 12);
    assert!((CHAT_INPUT.0 + CHAT_INPUT.2) - (inner.0 + inner.2) >= 12);
    assert!(inner.1 - CHAT_INPUT.1 >= 6);
    assert!((CHAT_INPUT.1 + CHAT_INPUT.3) - (inner.1 + inner.3) >= 6);
    assert!(inner.2 >= 180 && inner.3 >= 18);
}
