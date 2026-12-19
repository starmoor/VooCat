//! 大模型失败后恢复接通提示、历史不污染与空回复保护集成测试。

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use whisker_llm::client::LlmError;

use super::super::*;
use super::{ask_and_poll, ok_reply, react};
use crate::llm_fail::RECOVERY_LINE;
use crate::runtime::brain::{Ask, Brain, Memory};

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
