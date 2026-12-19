//! 调试窗口滚动视口卡片几何与控件落位单元测试。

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
    for &(label, r) in &super::super::cli_bar::CLI_BUTTON_RECTS {
        assert_eq!(
            SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &PANE_CARDS),
            SurfaceRole::Card,
            "CLI 快捷按钮「{label}」必须落在 PANE_CARDS 卡片内"
        );
    }
    for &(id, r) in &super::super::cli_bar::CLI_EDIT_RECTS {
        assert_eq!(
            SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &PANE_CARDS),
            SurfaceRole::Card,
            "CLI 输入框 {id} 必须落在 PANE_CARDS 卡片内"
        );
    }
}
