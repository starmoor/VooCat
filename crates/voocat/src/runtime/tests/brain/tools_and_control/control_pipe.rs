//! 控制管道请求丢弃、超时放弃、线程故障日志与内置工具分支完整性测试。

use serde_json::json;

use super::super::super::*;
use super::super::scratch;
use crate::runtime::brain::{Brain, Memory};

#[test]
fn a_reply_nobody_waits_for_is_logged() {
    let log = std::env::temp_dir().join(format!("voocat-dropped-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    // 管道线程等满 5 秒先回过超时，收回复的那头已经没了。主循环后来把这条办完，回复送不出去。
    let (tx, rx) = mpsc::channel();
    let (reply_tx, reply_rx) = mpsc::channel();
    drop(reply_rx);
    let long = format!(r#"{{"cmd":"sim-say","text":"{}"}}"#, "喵".repeat(500));
    tx.send(ControlRequest {
        line: long.clone(),
        reply: reply_tx,
        state: Arc::new(AtomicU8::new(REQ_PENDING)),
    })
    .unwrap();
    app.answer_control(&rx);
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("控制请求办完了但没人收回复") && text.contains("\"target\":\"control\""),
        "{text}"
    );
    // 进日志的只是开头一段，64 KiB 的一行不整句抄。整行是 JSON，省略号在 msg 的引号里。
    let line = text.lines().next().unwrap();
    assert!(line.contains("喵…\"}"), "{line}");
    let prefix = r#"{"cmd":"sim-say","text":""#;
    assert_eq!(
        line.matches("喵").count(),
        120 - prefix.chars().count(),
        "{line}"
    );
    // 有人收的时候不记。
    let (reply_tx, reply_rx) = mpsc::channel();
    tx.send(ControlRequest {
        line: r#"{"cmd":"status"}"#.into(),
        reply: reply_tx,
        state: Arc::new(AtomicU8::new(REQ_PENDING)),
    })
    .unwrap();
    app.answer_control(&rx);
    assert!(
        reply_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .is_ok()
    );
    assert_eq!(
        std::fs::read_to_string(&log)
            .unwrap()
            .matches("没人收回复")
            .count(),
        1
    );
    let _ = std::fs::remove_file(&log);
}

#[test]
fn an_abandoned_control_request_is_skipped_and_logged() {
    let dir = scratch("abandoned");
    let log = dir.join("voocat.log");
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let (tx, rx) = mpsc::channel();
    let (reply_tx, _reply_rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(REQ_ABANDONED));
    tx.send(ControlRequest {
        line: r#"{"cmd":"sim-say","text":"不该说出口"}"#.into(),
        reply: reply_tx,
        state,
    })
    .unwrap();
    app.answer_control(&rx);
    assert_eq!(app.world.speech(app.clock.mono()), None);
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("超时放弃") && text.contains("\"target\":\"control\""),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dead_pipe_thread_is_reported_once() {
    let log = std::env::temp_dir().join(format!("voocat-pipe-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    // 还在服务：什么都不记。
    app.pipe_death = Some(Arc::new(OnceLock::new()));
    app.report_pipe_death();
    assert!(
        !std::fs::read_to_string(&log)
            .unwrap_or_default()
            .contains("控制通道停了")
    );
    // 线程把原因写下了：记一句带原因的，之后不再重复。
    app.pipe_death = Some(Arc::new(OnceLock::new()));
    app.pipe_death
        .as_ref()
        .unwrap()
        .set("管道被关了".into())
        .unwrap();
    app.report_pipe_death();
    app.report_pipe_death();
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert_eq!(text.matches("控制通道停了").count(), 1, "{text}");
    assert!(
        text.contains("管道被关了") && text.contains("\"level\":\"error\""),
        "{text}"
    );
    assert!(app.pipe_death.is_none());
    // 没有控制通道的实例，比如 headless，不记。
    app.report_pipe_death();
    let _ = std::fs::remove_file(&log);
}

#[test]
fn every_builtin_tool_reaches_its_own_branch() {
    use super::super::super::super::driver::{BODY_TOOLS, BUILTIN_TOOLS};
    // 三处名单要一致：脑子发给大模型的、tool_exists 认的、run_tool 接得住的。
    // 前两处另有测试盯着，这里盯第三处：往名单里加了名字却忘了写分支，大模型调它只会得到“不认识”。
    assert_eq!(BUILTIN_TOOLS.len(), 14);
    assert_eq!(
        BUILTIN_TOOLS,
        &[
            "stretch",
            "pounce",
            "drink",
            "eat",
            "knead",
            "groom",
            "yawn",
            "nap",
            "react_mood",
            "remember",
            "forget",
            "set_reminder",
            "list_reminders",
            "cancel_reminder",
        ]
    );
    for name in BODY_TOOLS {
        assert!(BUILTIN_TOOLS.contains(name), "{name} 不在自带名单里");
    }
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    for name in BUILTIN_TOOLS {
        // 空参数调过去：每个自带的工具都要落到自己的分支，报的是参数不对或正常查询，不是不认识。
        let note = app.run_tool(name, Some(json!({})));
        assert!(!note.starts_with("不认识工具"), "{name}: {note}");
    }
}
