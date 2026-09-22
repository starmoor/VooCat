//! 运行时里大模型这条线的测试：回话接上规则版的话、工具调用、请求失败时的表现。

use super::*;
use crate::runtime::brain::{Ask, Brain, Memory};
use serde_json::json;
use whisker_core::mind::Reason;
use whisker_llm::ChatOutcome;

fn outcome(content: &str, tools: Vec<whisker_llm::ToolCall>) -> ChatOutcome {
    ChatOutcome {
        content: content.into(),
        tool_calls: tools,
        ..ChatOutcome::default()
    }
}

fn react() -> Ask {
    Ask::React {
        reason: Reason::Returned { minutes: 95 },
        fallback: "回来啦！午饭吃了什么好吃的？".into(),
        ms: 5000,
    }
}

/// 走一遍内核：规则版的话先说出来。
fn say_rule_line(app: &mut App) {
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
}

/// 临时目录，开头先把残留清掉：上次跑到一半被打断留下的文件会让条数对不上。
fn scratch_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("voocat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn brain_reply_follows_the_rule_line() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    say_rule_line(&mut app);
    app.use_brain_reply(react(), outcome("主人回来啦，消失了好久。", vec![]));
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("主人回来啦，消失了好久。")
    );
}

#[test]
fn empty_reply_keeps_the_rule_line() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    say_rule_line(&mut app);
    app.use_brain_reply(react(), outcome("   ", vec![]));
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("回来啦！午饭吃了什么好吃的？")
    );
}

#[test]
fn repeating_the_rule_line_verbatim_is_not_said_again() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    // 规则版的话早说过，气泡已经收了。
    app.world.say("回来啦！午饭吃了什么好吃的？", MonoMs(0), 0);
    assert_eq!(app.world.speech(app.clock.mono()), None);
    app.use_brain_reply(react(), outcome(" 回来啦！午饭吃了什么好吃的？ ", vec![]));
    assert_eq!(app.world.speech(app.clock.mono()), None);
    // 换了说法才值得再说一遍，哪怕规则版的那句已经收了。
    app.use_brain_reply(react(), outcome("主人回来啦～", vec![]));
    assert_eq!(app.world.speech(app.clock.mono()), Some("主人回来啦～"));
}

#[test]
fn reply_with_only_a_tool_does_the_tool_and_keeps_the_rule_line() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    say_rule_line(&mut app);
    let tool = whisker_llm::ToolCall::new("c1", "stretch", "{}");
    app.use_brain_reply(react(), outcome("", vec![tool]));
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("回来啦！午饭吃了什么好吃的？")
    );
    assert_eq!(
        app.world.behavior(),
        whisker_core::behavior::Behavior::Stretch
    );
}

#[test]
fn failed_request_only_logs() {
    let (mut app, rx, _script) = app_with_window(vec![]);
    let log = std::env::temp_dir().join(format!("voocat-llm-fail-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    app.brain = Some(Brain::fake(Memory::default(), |_| {
        Err(whisker_llm::client::LlmError::Status(
            402,
            "余额不足".into(),
        ))
    }));
    say_rule_line(&mut app);
    let local = app.local_now();
    assert!(app.brain.as_mut().unwrap().ask(&app.world, local, react()));
    // 等应答线程把失败还回来，中间主循环照常走。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut last_tick = None;
    while app.brain.as_ref().unwrap().pending_count() > 0 {
        assert!(std::time::Instant::now() < deadline, "应答线程没回话");
        thread::sleep(std::time::Duration::from_millis(5));
        app.step(&rx, &mut last_tick).unwrap();
    }
    // 规则版的话还在，没有多说也没有少说；失败记了一笔带原因的日志。
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("回来啦！午饭吃了什么好吃的？")
    );
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(text.contains("402"), "{text}");
    // 反应失败要说清楚后果：规则版的话已经说了，不是主人没等到回话。
    assert!(text.contains("规则版的话已经说了"), "{text}");
    let _ = std::fs::remove_file(&log);
}

#[test]
fn body_tools_run_once_per_reply() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let log = std::env::temp_dir().join(format!("voocat-body-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let before = app.world.needs();
    // 不饿还连吃十口：数值夹住了，体重却一口涨五点，一轮能从 30 吃到 76.5。
    let eats: Vec<_> = (0..10)
        .map(|i| whisker_llm::ToolCall::new(format!("c{i}"), "eat", "{}"))
        .collect();
    app.use_brain_reply(react(), outcome("", eats));
    let after = app.world.needs();
    assert_eq!(after.weight, before.weight + 1.5, "{before:?} -> {after:?}");
    assert_eq!(after.hunger, 0.0);
    // 拦下的九次每一条都留了痕。
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert_eq!(text.matches("这一轮已经做过").count(), 9, "{text}");
    // 不同的动作互不占位，一轮里各做一次。
    let tools = vec![
        whisker_llm::ToolCall::new("d", "drink", "{}"),
        whisker_llm::ToolCall::new("s", "stretch", "{}"),
    ];
    app.use_brain_reply(react(), outcome("", tools));
    assert_eq!(app.world.needs().thirst, 0.0);
    assert_eq!(
        app.world.behavior(),
        whisker_core::behavior::Behavior::Stretch
    );
    let _ = std::fs::remove_file(&log);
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
    assert!(first.starts_with("加了一条提醒"), "{first}");
    assert!(second.starts_with("加了一条提醒"), "{second}");
    let entries = crate::reminders::load(&app.reminders_path).unwrap();
    assert_eq!(entries.len(), 2);
    assert_ne!(entries[0].id, entries[1].id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn echoing_the_cut_rule_line_is_not_said_again() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    // 手动提醒可以很长，屏幕上只显示截断的那句。规则版的早说完了。
    let long = "喵".repeat(60);
    let ask = Ask::React {
        reason: Reason::Reminder { id: "r1".into() },
        fallback: long.clone(),
        ms: 6000,
    };
    app.use_brain_reply(
        ask.clone(),
        outcome(&whisker_core::world::fit_speech(&long), vec![]),
    );
    assert_eq!(
        app.world.speech(app.clock.mono()),
        None,
        "截断版在屏幕上就是同一句话"
    );
    // 换了说法才值得说。
    app.use_brain_reply(ask, outcome("该看看远处啦", vec![]));
    assert_eq!(app.world.speech(app.clock.mono()), Some("该看看远处啦"));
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
    assert!(note.starts_with("加了一条提醒"), "{note}");
    let entries = crate::reminders::load(&app.reminders_path).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].text, "看看远处");
    // 缺字段或时间写错都不落盘。
    assert_eq!(
        app.run_tool("set_reminder", Some(json!({"text": "x"}))),
        "every_minutes 要在 5 到 1440 之间"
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
fn chat_reply_is_remembered_for_next_time() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    app.use_brain_reply(
        Ask::Chat {
            text: "我叫小徐".into(),
        },
        outcome("记住啦，小徐。", vec![]),
    );
    assert_eq!(app.world.speech(app.clock.mono()), Some("记住啦，小徐。"));
    let history = app.brain.as_ref().unwrap().history();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].content, "我叫小徐");
    assert_eq!(history[1].role, whisker_llm::Role::Assistant);
}

#[test]
fn memory_survives_the_profile_round_trip() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let dir = scratch_dir("profile");
    app.profile_path = dir.join("profile.json");
    app.run_tool("remember", Some(json!({"note": "主人爱喝咖啡"})));
    app.save_profile();
    let saved = crate::profile::load(&app.profile_path)
        .unwrap()
        .expect("档案要写出来");
    assert_eq!(saved.memory, vec!["主人爱喝咖啡".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}
