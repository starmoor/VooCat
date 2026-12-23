//! 运行时大模型回话衔接、失败限频提示、身体工具单轮限次与记忆持久化测试。

use serde_json::json;
use whisker_core::mind::Reason;

use super::super::*;
use super::{outcome, react, say_rule_line, scratch_dir};
use crate::runtime::brain::{Ask, Brain, Memory};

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
fn failed_request_speaks_first_then_only_logs_within_an_hour() {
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
    let ask_and_wait = |app: &mut App| {
        say_rule_line(app);
        let local = app.local_now();
        assert!(app.brain.as_mut().unwrap().ask(&app.world, local, react()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut last_tick = None;
        while app.brain.as_ref().unwrap().pending_count() > 0 {
            assert!(std::time::Instant::now() < deadline, "应答线程没回话");
            thread::sleep(std::time::Duration::from_millis(5));
            app.step(&rx, &mut last_tick).unwrap();
        }
    };
    // 第一次 402：按与开箱第四幕共用的结果表说欠费，同时记日志。
    ask_and_wait(&mut app);
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));
    // 一小时内再次 402：只记日志，不顶掉规则版的话。
    ask_and_wait(&mut app);
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("回来啦！午饭吃了什么好吃的？")
    );
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(text.contains("402"), "{text}");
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
    let kcal_before = app.world.stomach().stomach_kcal;
    // 连发十次 eat 只执行一次：胃内仅入账一顿主食热量（110 kcal），饥饿仅触发一次即刻缓解。
    let eats: Vec<_> = (0..10)
        .map(|i| whisker_llm::ToolCall::new(format!("c{i}"), "eat", "{}"))
        .collect();
    app.use_brain_reply(react(), outcome("", eats));
    let after = app.world.needs();
    assert!(
        (app.world.stomach().stomach_kcal - (kcal_before + 110.0)).abs() < 1e-3,
        "kcal {kcal_before} -> {}",
        app.world.stomach().stomach_kcal
    );
    assert!(
        after.hunger < before.hunger && after.hunger > 0.0,
        "{before:?} -> {after:?}"
    );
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
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(text.contains("drink {} 喝了口"), "{text}");
    assert!(text.contains("stretch {} 伸了个懒腰"), "{text}");
    // 前一轮 `eat` 可能触发了带最小驻留时长（800ms）的照顾反馈行为，推进一拍后待办 `Stretch` 立刻生效。
    let next_now = MonoMs(app.clock.mono().0.saturating_add(900));
    app.world
        .handle(whisker_core::event::Event::Tick { now: next_now });
    assert_eq!(
        app.world.behavior(),
        whisker_core::behavior::Behavior::Stretch
    );
    let _ = std::fs::remove_file(&log);
}

#[test]
fn echoing_the_cut_rule_line_is_not_said_again() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    // 手动提醒可以很长，屏幕上只显示截断的那句。规则版的早说完了；R46 起提醒改写要求对应提醒仍在活跃态。
    let long = "喵".repeat(60);
    app.active_reminder = Some(crate::runtime::driver::PendingReminder {
        id: "r1".into(),
        text: long.clone(),
        ms: 6000,
        fired_persisted: true,
    });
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
