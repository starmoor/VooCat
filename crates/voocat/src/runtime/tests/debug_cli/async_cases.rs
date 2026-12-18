//! 调试窗口 CLI 后台异步派发、去重、输出截断与 SVG 导出的单元测试。

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use whisker_platform::debug::DebugCliCommand;

use super::super::*;
use super::unique_id;

#[test]
fn async_cli_dispatch_is_non_blocking_dedups_and_truncates_output() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let id = unique_id("async");
    app.id = id.clone();

    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let (started_tx, started_rx) = mpsc::channel::<Vec<String>>();
    app.dispatch_debug_cli_for_test(DebugCliCommand::Doctor, move |args, _dirs| {
        let _ = started_tx.send(args);
        rx.recv().unwrap_or_else(|_| Err("channel closed".into()))
    });
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("已在后台运行：doctor")),
        "{:?}",
        app.debug_feedback
    );
    let seen_args = started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("后台线程应已启动");
    assert_eq!(seen_args, vec!["doctor", "--id", id.as_str()]);

    // 同命令尚在执行时重复触发应被去重。
    app.dispatch_debug_cli_for_test(DebugCliCommand::Doctor, |_, _| {
        panic!("去重后不应再次启动 runner")
    });
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("正在后台执行")),
        "{:?}",
        app.debug_feedback
    );

    let many_lines = (1..=15)
        .map(|i| format!("line-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    tx.send(Ok(many_lines)).unwrap();

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_debug_window().unwrap();
        if app
            .debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：doctor"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：doctor")),
        "{:?}",
        app.debug_feedback
    );
    assert!(app.debug_log_text.contains("line-1"));
    assert!(app.debug_log_text.contains("line-12"));
    assert!(!app.debug_log_text.contains("line-13"));
    assert!(app.debug_log_text.contains("其余 3 行已省略"));

    // 失败分支应回填错误信息。
    app.dispatch_debug_cli_for_test(DebugCliCommand::LlmPing, |_, _| Err("连接被拒绝".into()));
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_debug_window().unwrap();
        if app
            .debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：llm ping"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：llm ping")),
        "{:?}",
        app.debug_feedback
    );
    assert!(app.debug_log_text.contains("连接被拒绝"));

    // usage --tokens 应以异步子命令派发并回填输出。
    let (tok_tx, tok_rx) = mpsc::channel::<Vec<String>>();
    app.dispatch_debug_cli_for_test(DebugCliCommand::UsageTokens, move |args, _dirs| {
        let _ = tok_tx.send(args);
        Ok("in 120 / out 30 / cr 45 / cw 12".into())
    });
    assert_eq!(
        tok_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        vec!["usage", "--tokens"]
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_debug_window().unwrap();
        if app
            .debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：usage --tokens"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：usage --tokens")),
        "{:?}",
        app.debug_feedback
    );
    assert!(
        app.debug_log_text
            .contains("in 120 / out 30 / cr 45 / cw 12")
    );
}

#[test]
fn dump_terrain_svg_dispatches_async_path_dedups_and_reports_errors() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.id = "../bad".into();
    app.dispatch_debug_cli_for_test(DebugCliCommand::DumpTerrainSvg, |_, _| {
        unreachable!("非法实例 ID 不应启动后台 runner")
    });
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：dump-terrain --svg")),
        "{:?}",
        app.debug_feedback
    );

    let id = unique_id("svg");
    app.id = id.clone();
    let expected_path = app.dirs.home.join("logs").join(format!("terrain-{id}.svg"));
    let expected_str = expected_path.to_string_lossy().into_owned();
    let expected_display = whisker_core::paths::display_path(&expected_path);

    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let (args_tx, args_rx) = mpsc::channel::<Vec<String>>();
    app.dispatch_debug_cli_for_test(DebugCliCommand::DumpTerrainSvg, move |args, _dirs| {
        let _ = args_tx.send(args);
        rx.recv().unwrap_or_else(|_| Err("channel closed".into()))
    });
    let seen = args_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("SVG 导出后台线程应已启动");
    assert_eq!(
        seen,
        vec![
            "dump-terrain",
            "--from-file",
            "-",
            "--svg",
            expected_str.as_str()
        ]
    );
    // 执行期间重复触发应被去重。
    app.dispatch_debug_cli_for_test(DebugCliCommand::DumpTerrainSvg, |_, _| {
        panic!("去重后不应重复启动 SVG runner")
    });
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("正在后台执行")),
        "{:?}",
        app.debug_feedback
    );

    tx.send(Ok("完成（无输出）".into())).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_debug_window().unwrap();
        if app
            .debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：dump-terrain --svg"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：dump-terrain --svg")),
        "{:?}",
        app.debug_feedback
    );
    assert!(
        app.debug_log_text.contains(&expected_display),
        "{}",
        app.debug_log_text
    );

    // 失败时回填错误信息。
    app.dispatch_debug_cli_for_test(DebugCliCommand::DumpTerrainSvg, |_, _| {
        Err("SVG 渲染失败".into())
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_debug_window().unwrap();
        if app
            .debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：dump-terrain --svg"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：dump-terrain --svg")),
        "{:?}",
        app.debug_feedback
    );
    assert!(
        app.debug_log_text.contains("SVG 渲染失败"),
        "{}",
        app.debug_log_text
    );
}
