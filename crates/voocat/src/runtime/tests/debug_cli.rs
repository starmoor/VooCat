//! 调试窗口 CLI 快捷入口参数校验、内存态直调与后台异步派发回填单元测试（不访问真实网络）。
//! 子模块导航：异步派发、去重与 SVG 导出测试 `async_cases`。

use std::sync::atomic::{AtomicU64, Ordering};

use whisker_platform::debug::DebugCliCommand;

use super::*;

mod async_cases;

fn unique_id(tag: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "cli-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[test]
fn build_cli_args_covers_external_commands_and_rejects_invalid_inputs() {
    assert_eq!(
        App::debug_cli_args_for_test(&DebugCliCommand::Doctor, "cat-9").unwrap(),
        ["doctor", "--id", "cat-9"]
    );
    assert_eq!(
        App::debug_cli_args_for_test(&DebugCliCommand::UsageSummary, "cat-9").unwrap(),
        ["usage", "--summary"]
    );
    assert_eq!(
        App::debug_cli_args_for_test(&DebugCliCommand::UsageTokens, "cat-9").unwrap(),
        ["usage", "--tokens"]
    );
    assert_eq!(
        App::debug_cli_args_for_test(&DebugCliCommand::InstanceStart { id: "  ".into() }, "cat-9")
            .unwrap(),
        ["instance", "start"]
    );
    assert_eq!(
        App::debug_cli_args_for_test(
            &DebugCliCommand::InstanceStart { id: "cat-2".into() },
            "cat-9"
        )
        .unwrap(),
        ["instance", "start", "--id", "cat-2"]
    );
    assert!(
        App::debug_cli_args_for_test(
            &DebugCliCommand::InstanceStart {
                id: "../bad".into()
            },
            "cat-9"
        )
        .is_err()
    );
    assert_eq!(
        App::debug_cli_args_for_test(&DebugCliCommand::InstanceStop { id: "".into() }, "cat-9")
            .unwrap(),
        ["instance", "stop", "--id", "cat-9"]
    );
    assert_eq!(
        App::debug_cli_args_for_test(
            &DebugCliCommand::InstanceStop { id: "cat-3".into() },
            "cat-9"
        )
        .unwrap(),
        ["instance", "stop", "--id", "cat-3"]
    );
    assert!(
        App::debug_cli_args_for_test(
            &DebugCliCommand::InstanceStop {
                id: "bad/id".into()
            },
            "cat-9"
        )
        .is_err()
    );
    assert_eq!(
        App::debug_cli_args_for_test(&DebugCliCommand::LlmPing, "cat-9").unwrap(),
        ["llm", "ping"]
    );
    assert!(
        App::debug_cli_args_for_test(&DebugCliCommand::Replay { path: "   ".into() }, "cat-9")
            .is_err()
    );
    assert!(
        App::debug_cli_args_for_test(
            &DebugCliCommand::Replay {
                path: "--sample".into()
            },
            "cat-9"
        )
        .is_err()
    );
    assert_eq!(
        App::debug_cli_args_for_test(
            &DebugCliCommand::Replay {
                path: "rec.ndjson".into()
            },
            "cat-9"
        )
        .unwrap(),
        ["replay", "rec.ndjson"]
    );
    assert!(App::debug_cli_args_for_test(&DebugCliCommand::ModReload, "cat-9").is_err());
    assert!(App::debug_cli_args_for_test(&DebugCliCommand::DumpTerrainSvg, "cat-9").is_err());
}

#[test]
fn in_memory_cli_commands_update_feedback_and_log() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.id = unique_id("mem");

    for kind in ["passive", "interactive", "ack", "  "] {
        app.dispatch_debug_cli_for_test(
            DebugCliCommand::SimSay {
                text: format!("测试说话-{kind}"),
                kind: kind.into(),
            },
            |_, _| unreachable!("内存态命令不应触发后台 runner"),
        );
        assert!(
            app.debug_feedback
                .as_ref()
                .is_some_and(|(_, s)| s.contains("CLI 完成：sim-say")),
            "kind={kind:?}, feedback={:?}",
            app.debug_feedback
        );
    }
    app.dispatch_debug_cli_for_test(
        DebugCliCommand::SimSay {
            text: "非法档位".into(),
            kind: "bogus".into(),
        },
        |_, _| unreachable!(),
    );
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：sim-say")),
        "{:?}",
        app.debug_feedback
    );

    app.dispatch_debug_cli_for_test(DebugCliCommand::DumpTerrain, |_, _| unreachable!());
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：dump-terrain")),
        "{:?}",
        app.debug_feedback
    );
    assert!(
        app.debug_log_text.contains("个平台"),
        "{}",
        app.debug_log_text
    );

    app.dispatch_debug_cli_for_test(DebugCliCommand::ModReload, |_, _| unreachable!());
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 完成：mod reload")),
        "{:?}",
        app.debug_feedback
    );

    app.dispatch_debug_cli_for_test(
        DebugCliCommand::SimMicro {
            id: "ear_twitch".into(),
        },
        |_, _| unreachable!(),
    );
    assert!(
        app.debug_log_text.contains("sim-micro"),
        "{}",
        app.debug_log_text
    );

    // 无效参数直接在前端反馈错误，不启动后台线程。
    app.dispatch_debug_cli_for_test(
        DebugCliCommand::Replay {
            path: String::new(),
        },
        |_, _| unreachable!(),
    );
    assert!(
        app.debug_feedback
            .as_ref()
            .is_some_and(|(_, s)| s.contains("CLI 失败：replay")),
        "{:?}",
        app.debug_feedback
    );
}
