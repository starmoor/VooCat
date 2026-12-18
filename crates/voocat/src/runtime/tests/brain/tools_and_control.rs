//! 运行时内置工具校验、批量截断、提醒后台写盘与控制通道日志测试。

use serde_json::json;

use super::super::*;
use super::{outcome, react, scratch, scratch_dir, wait_for_entries};
use crate::runtime::brain::{Brain, Memory};

#[test]
fn without_the_worker_a_reminder_is_reported_as_not_written() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    app.worker = None;
    assert_eq!(
        app.run_tool(
            "set_reminder",
            Some(json!({"text": "看看远处", "every_minutes": 45}))
        ),
        "后台线程不在，提醒没写"
    );
}

#[test]
fn two_reminders_in_one_reply_both_land() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let dir = scratch_dir("tool-twice");
    app.reminders_path = dir.join("reminders.json");
    let add = |app: &mut App, text: &str| {
        app.run_tool(
            "set_reminder",
            Some(json!({"text": text, "every_minutes": 30})),
        )
    };
    // 一轮里连加两条，落盘只隔几毫秒。模型看不到工具的结果，撞号不能丢第二条。
    let first = add(&mut app, "看看远处");
    let second = add(&mut app, "站起来走走");
    assert_eq!(first, "提醒在后台写，写好了会重读提醒表");
    assert_eq!(second, "提醒在后台写，写好了会重读提醒表");
    wait_for_entries(&app.reminders_path, 2);
    app.poll_worker();
    let entries = crate::reminders::load(&app.reminders_path).unwrap();
    assert_eq!(entries.len(), 2);
    assert_ne!(entries[0].id, entries[1].id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remember_and_forget_tools_touch_memory() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    assert_eq!(
        app.run_tool("remember", Some(json!({"note": "主人讨厌开会"}))),
        "记下了，现在 1 条"
    );
    assert_eq!(app.run_tool("remember", Some(json!({}))), "没给 note");
    assert_eq!(
        app.run_tool("forget", Some(json!({"needle": "开会"}))),
        "忘掉了"
    );
    assert!(app.brain.as_ref().unwrap().memory.notes.is_empty());
    assert_eq!(app.run_tool("nope", None), "不认识工具 nope");
}

#[test]
fn set_reminder_tool_writes_the_file_and_reloads() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let dir = scratch_dir("tool");
    app.reminders_path = dir.join("reminders.json");
    let note = app.run_tool(
        "set_reminder",
        Some(json!({"text": "看看远处", "every_minutes": 45, "from": "9:00", "to": "18:00"})),
    );
    // 写盘在后台线程上，主循环拿到的是“交出去了”，落盘后由 poll_worker 重读提醒表。
    assert_eq!(note, "提醒在后台写，写好了会重读提醒表");
    wait_for_entries(&app.reminders_path, 1);
    app.poll_worker();
    let entries = crate::reminders::load(&app.reminders_path).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].text, "看看远处");
    // 缺字段或时间写错都不落盘。
    assert_eq!(
        app.run_tool("set_reminder", Some(json!({"text": "x"}))),
        "请提供 in_minutes、at、daily_at 或 every_minutes 之一"
    );
    assert!(
        app.run_tool(
            "set_reminder",
            Some(json!({"text": "x", "every_minutes": 30, "from": "9:00"}))
        )
        .contains("一起给")
    );
    assert!(
        app.run_tool(
            "set_reminder",
            Some(json!({"text": "x", "every_minutes": 30, "from": "nine", "to": "10:00"}))
        )
        .contains("不是 9:00")
    );
    // 话先清洗再判空，只剩空白的等于没给。太长的在调用侧就拦下并说出上限，不靠写盘时悄悄截。
    assert_eq!(
        app.run_tool(
            "set_reminder",
            Some(json!({"text": " \n\t ", "every_minutes": 30}))
        ),
        "没给 text"
    );
    let long = "长".repeat(crate::reminders::MAX_TEXT_CHARS + 1);
    let note = app.run_tool(
        "set_reminder",
        Some(json!({"text": long, "every_minutes": 30})),
    );
    assert!(note.contains("太长了"), "{note}");
    assert_eq!(
        crate::reminders::load(&app.reminders_path).unwrap().len(),
        1,
        "被拦下的都不落盘"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_flood_of_tool_calls_is_cut_off_after_the_cap() {
    use super::super::super::driver::MAX_TOOL_CALLS_PER_REPLY;
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let dir = scratch_dir("tool-flood");
    app.reminders_path = dir.join("reminders.json");
    let log = std::env::temp_dir().join(format!("voocat-flood-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    // 条数由模型给。每个 set_reminder 都要抢一次提醒表的锁再写盘，全做的话主循环要卡很久，表也被灌满。
    let flood = 50;
    let tools: Vec<_> = (0..flood)
        .map(|i| {
            whisker_llm::ToolCall::new(
                format!("r{i}"),
                "set_reminder",
                r#"{"text":"喝水","every_minutes":30}"#,
            )
        })
        .collect();
    app.use_brain_reply(react(), outcome("", tools));
    wait_for_entries(&app.reminders_path, MAX_TOOL_CALLS_PER_REPLY);
    app.poll_worker();
    let entries = crate::reminders::load(&app.reminders_path).unwrap();
    assert_eq!(entries.len(), MAX_TOOL_CALLS_PER_REPLY);
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains(&format!(
            "只做前 {MAX_TOOL_CALLS_PER_REPLY} 个，其余 {} 个不做",
            flood - MAX_TOOL_CALLS_PER_REPLY
        )),
        "{text}"
    );
    // 话照常说，拦的只是工具。
    let _ = std::fs::remove_file(&log);
    let _ = std::fs::remove_dir_all(&dir);
}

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
    use super::super::super::driver::{BODY_TOOLS, BUILTIN_TOOLS};
    // 三处名单要一致：脑子发给大模型的、tool_exists 认的、run_tool 接得住的。
    // 前两处另有测试盯着，这里盯第三处：往名单里加了名字却忘了写分支，大模型调它只会得到“不认识”。
    assert_eq!(BUILTIN_TOOLS.len(), 9);
    assert_eq!(
        BUILTIN_TOOLS,
        &[
            "stretch",
            "pounce",
            "drink",
            "eat",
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
