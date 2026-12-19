//! 运行时内置工具校验、批量截断、提醒后台写盘与控制通道日志测试。

use serde_json::json;

use super::super::*;
use super::{outcome, react, scratch_dir, wait_for_entries};
use crate::runtime::brain::{Brain, Memory};

mod control_pipe;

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
