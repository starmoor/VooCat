//! 大模型失败时的基础回应集成测试：按原因说话、配置错一次、临时错一小时一次、恢复报接通、聊天按同表说。

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use whisker_core::mind::{Back, Reason};
use whisker_llm::{ChatOutcome, client::LlmError};

use super::*;
use crate::llm_fail::{RECOVERY_LINE, TRANSIENT_COOLDOWN_MS};
use crate::runtime::brain::{Ask, Brain, Memory};

fn react() -> Ask {
    Ask::React {
        reason: Reason::Returned {
            minutes: 95,
            back: Back::Long,
        },
        fallback: "回来啦！午饭吃了什么好吃的？".into(),
        ms: 5000,
    }
}

fn ok_reply(content: &str) -> Result<ChatOutcome, LlmError> {
    Ok(ChatOutcome {
        content: content.into(),
        ..ChatOutcome::default()
    })
}

fn ask_and_poll(app: &mut App, rx: &Receiver<ControlRequest>, ask: Ask) {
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

#[test]
fn first_success_after_failure_speaks_connected_once() {
    let step = Arc::new(AtomicUsize::new(0));
    let step_ref = Arc::clone(&step);
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), move |_| {
        match step_ref.fetch_add(1, Ordering::SeqCst) {
            0 => Err(LlmError::Status(402, "欠费".into())),
            // 恢复后的第一次成功哪怕模型没给新话，猫也要说一句接通了。
            1 => ok_reply(""),
            // 第二次成功不再重复说接通了。
            _ => ok_reply("主人回来啦～"),
        }
    }));
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));

    app.world.say("", MonoMs(0), 0);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some(RECOVERY_LINE));

    app.world.say("", MonoMs(0), 0);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("主人回来啦～"));
}

#[test]
fn chat_recovery_prepends_connected_without_polluting_history() {
    let step = Arc::new(AtomicUsize::new(0));
    let step_ref = Arc::clone(&step);
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), move |_| {
        match step_ref.fetch_add(1, Ordering::SeqCst) {
            0 => Err(LlmError::Transport("断网".into())),
            _ => ok_reply("我在呢"),
        }
    }));
    ask_and_poll(
        &mut app,
        &rx,
        Ask::Chat {
            text: "在吗".into(),
        },
    );
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("呼叫发不出去，看看网络和地址")
    );

    ask_and_poll(
        &mut app,
        &rx,
        Ask::Chat {
            text: "现在呢".into(),
        },
    );
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("和喵星重新接通了！我在呢")
    );
    // 聊天历史里只记模型原话，不把“接通了”带进下一轮提示词。
    let history = app.brain.as_ref().unwrap().history();
    assert_eq!(history.len(), 2);
    assert_eq!(history[1].content, "我在呢");
}

#[test]
fn recovery_is_preserved_when_bubble_is_busy_during_react() {
    let step = Arc::new(AtomicUsize::new(0));
    let step_ref = Arc::clone(&step);
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), move |_| {
        match step_ref.fetch_add(1, Ordering::SeqCst) {
            0 => Err(LlmError::Status(402, "欠费".into())),
            _ => ok_reply(""),
        }
    }));
    // 第一次失败：说出欠费提示。
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));

    // 气泡里还挂着失败提示（与规则版那句不同），此时有一次 React 成功：
    // 不顶掉当前气泡，也不吞掉恢复标记。
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵星电话卡欠费了"));

    // 气泡空出来后下一次成功，照常报出接通了。
    app.world.say("", MonoMs(0), 0);
    ask_and_poll(&mut app, &rx, react());
    assert_eq!(app.world.speech(app.clock.mono()), Some(RECOVERY_LINE));
}

#[test]
fn empty_chat_reply_without_tools_does_not_claim_recovered() {
    let step = Arc::new(AtomicUsize::new(0));
    let step_ref = Arc::clone(&step);
    let (mut app, rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), move |_| {
        match step_ref.fetch_add(1, Ordering::SeqCst) {
            0 => Err(LlmError::Transport("断网".into())),
            1 => ok_reply("   "),
            _ => ok_reply("回来啦"),
        }
    }));
    ask_and_poll(
        &mut app,
        &rx,
        Ask::Chat {
            text: "在吗".into(),
        },
    );
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("呼叫发不出去，看看网络和地址")
    );
    // 空回复不拼“和喵星重新接通了！喵……我刚刚走神了。”，且保留恢复标记。
    ask_and_poll(
        &mut app,
        &rx,
        Ask::Chat {
            text: "还在吗".into(),
        },
    );
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("喵……我刚刚走神了。")
    );
    // 真正拿到回复时才报接通。
    ask_and_poll(
        &mut app,
        &rx,
        Ask::Chat {
            text: "真在吗".into(),
        },
    );
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("和喵星重新接通了！回来啦")
    );
}
