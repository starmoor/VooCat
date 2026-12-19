//! 大模型失败时的基础回应集成测试：按原因说话、配置错一次、临时错一小时一次、聊天按同表说；恢复测试见 `recovery`。

use std::sync::{Arc, Mutex};

use whisker_core::mind::{Back, Reason};
use whisker_llm::{ChatOutcome, client::LlmError};

use super::*;
use crate::llm_fail::TRANSIENT_COOLDOWN_MS;
use crate::runtime::brain::{Ask, Brain, Memory};

mod recovery;

pub(super) fn react() -> Ask {
    Ask::React {
        reason: Reason::Returned {
            minutes: 95,
            back: Back::Long,
        },
        fallback: "回来啦！午饭吃了什么好吃的？".into(),
        ms: 5000,
    }
}

pub(super) fn ok_reply(content: &str) -> Result<ChatOutcome, LlmError> {
    Ok(ChatOutcome {
        content: content.into(),
        ..ChatOutcome::default()
    })
}

pub(super) fn ask_and_poll(app: &mut App, rx: &Receiver<ControlRequest>, ask: Ask) {
    let local = app.local_now();
    assert!(app.brain.as_mut().unwrap().ask(&app.world, local, ask));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut last_tick = None;
    while app.brain.as_ref().unwrap().pending_count() > 0 {
        assert!(std::time::Instant::now() < deadline, "应答线程没回话");
        thread::sleep(std::time::Duration::from_millis(5));
        app.step(rx, &mut last_tick).unwrap();
    }
}

#[test]
fn config_failure_speaks_once_per_startup_then_keeps_rule_line() {
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| {
        Err(LlmError::Status(401, "invalid api key".into()))
    }));
    // 第一次 401：说暗号不对。
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("喵星不认这个暗号，key 再看看")
    );
    // 过了两小时再来一次 401：不再重复说，规则版的话原样保留。
    app.clock = app.clock.clone().aged(MonoMs(TRANSIENT_COOLDOWN_MS * 2));
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("回来啦！午饭吃了什么好吃的？")
    );
}

#[test]
fn transient_failure_repeats_after_one_hour() {
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| {
        Err(LlmError::Status(429, "rate limit".into()))
    }));
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));

    // 59 分钟后不重复说。
    app.clock = app.clock.clone().aged(MonoMs(59 * 60_000));
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("回来啦！午饭吃了什么好吃的？")
    );

    // 满一小时后再说一次。
    app.clock = app.clock.clone().aged(MonoMs(2 * 60_000));
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));
}

#[test]
fn react_failure_does_not_clobber_unrelated_speech_or_consume_quota() {
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| {
        Err(LlmError::Status(404, "model not found".into()))
    }));
    // 气泡里正说着对主人的回答，不是规则版那句：404 不插嘴，也不消耗“每次启动一次”的额度。
    app.world.say("记住啦，小徐。", app.clock.mono(), 60_000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("记住啦，小徐。"));

    // 气泡空出来后再遇 404，照样能说那一次。
    app.world.say("", MonoMs(0), 0);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("这个地址上没有星球，地址和模型名再看看")
    );
}

#[test]
fn chat_failure_uses_the_shared_table_every_time() {
    let script: Arc<Mutex<Vec<LlmError>>> = Arc::new(Mutex::new(vec![
        LlmError::Stream("empty".into()),
        LlmError::Status(500, "boom".into()),
        LlmError::Transport("timeout".into()),
        LlmError::Status(401, "bad key".into()),
        LlmError::Status(401, "bad key".into()),
    ]));
    let script_ref = Arc::clone(&script);
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), move |_| {
        Err(script_ref.lock().unwrap().pop().unwrap())
    }));
    let expected = [
        "喵星不认这个暗号，key 再看看",
        "喵星不认这个暗号，key 再看看",
        "呼叫发不出去，看看网络和地址",
        "喵星回了个怪声音",
        "接通了但对面不说话，模型名再看看",
    ];
    for want in expected {
        ask_and_poll(
            &mut app,
            &rx,
            Ask::Chat {
                text: "在吗".into(),
            },
        );
        assert_eq!(app.world.speech(app.clock.mono()), Some(want));
    }
}
