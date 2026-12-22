//! 番茄钟独立迷你计时浮窗快照格式化与标签切换的单元测试。

use super::*;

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
