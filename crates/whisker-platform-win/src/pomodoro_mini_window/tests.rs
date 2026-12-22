//! 番茄钟独立迷你计时浮窗快照格式化、布局边界与多 DPI 命中测试回归单元测试。

use super::paint::{
    MINI_BTN_H, MINI_BTN_W, MINI_BTN_XS, MINI_BTN_Y, MINI_PROGRESS_RECT, MINI_TIME_RECT,
    scaled_rect,
};
use super::*;
use crate::ui::{
    floating_shell::{SHELL_HEADER_H, ShellHit, close_button_rect, hit_test, title_rect},
    scale_dpi,
};

fn rect_overlaps(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && a.0 + a.2 > b.0 && a.1 < b.1 + b.3 && a.1 + a.3 > b.1
}

#[test]
fn mini_snapshot_formats_labels_and_mm_ss() {
    let focus = MiniPomodoroSnapshot {
        phase: MiniPomodoroPhase::Focus,
        remaining_secs: 24 * 60 + 5,
        progress_permille: 40,
        paused: false,
    };
    assert_eq!(focus.phase_label(), "专注中");
    assert_eq!(focus.pause_button_label(), "暂停");
    assert_eq!(focus.format_mm_ss(), "24:05");
    let paused = MiniPomodoroSnapshot {
        paused: true,
        remaining_secs: 99 * 60 + 99,
        ..focus
    };
    assert_eq!(paused.phase_label(), "已暂停");
    assert_eq!(paused.pause_button_label(), "继续");
    assert_eq!(paused.format_mm_ss(), "99:59");
}

#[test]
fn mini_window_layout_and_hit_zones_hold_across_dpis() {
    let title = title_rect(CLIENT_W);
    let close = close_button_rect(CLIENT_W);
    let timer = (
        MINI_TIME_RECT.0,
        MINI_TIME_RECT.1,
        MINI_TIME_RECT.2 - MINI_TIME_RECT.0,
        MINI_TIME_RECT.3 - MINI_TIME_RECT.1,
    );
    let regions = [
        ("title", title),
        ("close", close),
        ("timer", timer),
        ("progress", MINI_PROGRESS_RECT),
        (
            "btn_toggle",
            (MINI_BTN_XS[0], MINI_BTN_Y, MINI_BTN_W, MINI_BTN_H),
        ),
        (
            "btn_skip",
            (MINI_BTN_XS[1], MINI_BTN_Y, MINI_BTN_W, MINI_BTN_H),
        ),
        (
            "btn_stop",
            (MINI_BTN_XS[2], MINI_BTN_Y, MINI_BTN_W, MINI_BTN_H),
        ),
    ];

    for (name, r) in regions {
        assert!(
            r.0 >= 0 && r.1 >= 0 && r.0 + r.2 <= CLIENT_W && r.1 + r.3 <= CLIENT_H,
            "{name} 超出客户端边界：{r:?}"
        );
    }
    assert!(close.1 + close.3 <= SHELL_HEADER_H);
    assert!(title.1 + title.3 <= SHELL_HEADER_H);
    for i in 0..regions.len() {
        for j in (i + 1)..regions.len() {
            assert!(
                !rect_overlaps(regions[i].1, regions[j].1),
                "{} 与 {} 发生重叠",
                regions[i].0,
                regions[j].0
            );
        }
    }

    for dpi in [96, 120, 144, 192] {
        let cw = scale_dpi(CLIENT_W, dpi);
        let ch = scale_dpi(CLIENT_H, dpi);
        let close_rc = scaled_rect(close.0, close.1, close.0 + close.2, close.1 + close.3, dpi);
        assert!(close_rc.right <= cw && close_rc.bottom <= scale_dpi(SHELL_HEADER_H, dpi));
        assert_eq!(
            hit_test(
                CLIENT_W,
                dpi,
                (close_rc.left + close_rc.right) / 2,
                (close_rc.top + close_rc.bottom) / 2
            ),
            ShellHit::Close
        );
        assert_eq!(
            hit_test(CLIENT_W, dpi, scale_dpi(20, dpi), scale_dpi(16, dpi)),
            ShellHit::Drag
        );
        let btn_rc = scaled_rect(
            MINI_BTN_XS[2],
            MINI_BTN_Y,
            MINI_BTN_XS[2] + MINI_BTN_W,
            MINI_BTN_Y + MINI_BTN_H,
            dpi,
        );
        assert!(btn_rc.right <= cw && btn_rc.bottom <= ch);
        assert_eq!(
            hit_test(CLIENT_W, dpi, btn_rc.left + 2, btn_rc.top + 2),
            ShellHit::Client
        );
    }
}
