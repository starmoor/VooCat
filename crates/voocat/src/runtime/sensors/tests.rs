//! 感知层基础辅助（全屏覆盖判定与忽略进程匹配）单元测试。

use super::{covers, is_ignored_process};
use whisker_core::geom::Rect;

#[test]
fn covering_needs_both_edges_beyond() {
    let screen = Rect::new(0, 0, 1920, 1080);
    assert!(covers(Rect::new(-10, -10, 1940, 1100), screen));
    assert!(!covers(Rect::new(0, 0, 1920, 1040), screen));
    // 副屏摆在主屏左边时坐标是负的，右缘照样要超出显示器的右缘才算盖住。
    let left = Rect::new(-1920, 0, 1920, 1080);
    assert!(covers(Rect::new(-1920, 0, 1920, 1080), left));
    assert!(!covers(Rect::new(-1920, 0, 1900, 1080), left));
}

#[test]
fn ignored_processes_match_basename_case_insensitively() {
    assert!(is_ignored_process(r"C:\Windows\System32\CTFMON.EXE"));
    assert!(is_ignored_process("/sys/TextInputHost.exe"));
    assert!(is_ignored_process("ctfmon.exe"));
    assert!(is_ignored_process(r"C:/Windows\ctfmon.exe\"));
    assert!(!is_ignored_process(r"C:\Program Files\Code\Code.exe"));
    assert!(!is_ignored_process(""));
}
