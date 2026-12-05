//! 运行时 mod 说话钩子、信号派发、定时器与说话排队测试。

use std::{sync::mpsc, time::Duration};

use serde_json::json;
use whisker_core::{
    behavior::Behavior,
    effect::Effect,
    event::Event,
    mind::{Back, Reason},
    perceive::{Away, Lifecycle, Signal},
    time::{MonoMs, UnixMs},
};
use whisker_llm::client::LlmError;

use super::{app_with_mods, clean, clear_bubble, mods_dir, write_mod};
use crate::runtime::{
    App,
    brain::{Brain, Memory},
    control::{Control, handle},
};

fn clear_memory(app: &mut App) {
    app.memory_without_brain = Memory::default();
}

#[test]
fn a_speech_hook_rewrites_the_rule_line_and_runs_its_intents() {
    let root = mods_dir("speech");
    write_mod(
        &root,
        "polite",
        "permissions = [\"speak\", \"act\"]\n",
        r#"
        voocat.on("speech", function(info)
            if info.reason == "water" then
                voocat.act("stretch")
                return " 劳驾，喝口水\n再忙，好吗？ "
            end
        end)
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    // 规则版的话由内核先说出来，运行时收到 Speak 才去问 mod。
    app.world.say("主人，喝口水吧～", app.clock.mono(), 3000);
    app.execute(Effect::Speak {
        reason: Reason::Water,
        text: "主人，喝口水吧～".into(),
        ms: 3000,
    })
    .unwrap();
    // 换成了 mod 的话，换行并成空格。
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("劳驾，喝口水 再忙，好吗？")
    );
    // 钩子里顺手交出的动作做了：伸懒腰既改数值也做动画。
    assert_eq!(app.world.behavior(), Behavior::Stretch);
    // 别的原因它不接话，原话不动。
    app.world.say("回来啦", app.clock.mono(), 3000);
    app.execute(Effect::Speak {
        reason: Reason::Returned {
            minutes: 5,
            back: Back::Short,
        },
        text: "回来啦".into(),
        ms: 3000,
    })
    .unwrap();
    assert_eq!(app.world.speech(app.clock.mono()), Some("回来啦"));
    clean(&root);
}

#[test]
fn the_brain_is_told_the_rewritten_line_as_the_rule_line() {
    let root = mods_dir("speak-brain");
    write_mod(
        &root,
        "shouter",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("speech", function(info)
            return string.upper(info.text)
        end)
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    let (seen_tx, seen_rx) = mpsc::channel::<Vec<whisker_llm::Message>>();
    app.brain = Some(Brain::fake(Memory::default(), move |job| {
        let _ = seen_tx.send(job.messages.clone());
        Err(LlmError::Stream("测试不开网络".into()))
    }));
    app.execute(Effect::Speak {
        reason: Reason::Water,
        text: "drink water".into(),
        ms: 3000,
    })
    .unwrap();
    let messages = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    // 大模型得知的规则版的话是改写后的，不是被换掉的那句。
    assert!(messages[1].content.contains("DRINK WATER"), "{messages:?}");
    assert!(!messages[1].content.contains("drink water"), "{messages:?}");
    assert_eq!(app.world.speech(app.clock.mono()), Some("DRINK WATER"));
    clean(&root);
}

#[test]
fn a_signal_hook_sees_how_long_the_owner_was_away() {
    let root = mods_dir("signal");
    write_mod(
        &root,
        "greeter",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("signal", function(sig)
            if sig.name == "returned" and sig.detail.minutes >= 60 then
                voocat.say("你走了 " .. sig.detail.minutes .. " 分钟")
            end
        end)
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    let now = app.clock.unix();
    app.mod_signal(&Signal::Returned(Box::new(Away {
        left: UnixMs(now.0 - 95 * 60_000),
        back: now,
    })));
    assert_eq!(app.world.speech(app.clock.mono()), Some("你走了 95 分钟"));
    // 走得不久它不吭声，别的信号也不理。
    clear_bubble(&mut app);
    app.mod_signal(&Signal::Returned(Box::new(Away {
        left: UnixMs(now.0 - 5 * 60_000),
        back: now,
    })));
    app.mod_signal(&Signal::Booted);
    assert_eq!(app.world.speech(app.clock.mono()), None);
    clean(&root);
}

#[test]
fn signals_the_mind_has_seen_reach_mods_from_the_main_loop() {
    let root = mods_dir("loop");
    write_mod(
        &root,
        "watcher",
        "permissions = [\"memory\"]\n",
        r#"
        voocat.on("signal", function(sig)
            local what = sig.name
            if sig.detail.event then what = what .. ":" .. sig.detail.event end
            voocat.remember("看见 " .. what)
        end)
        "#,
    );
    let (mut app, rx) = app_with_mods(&root);
    // 锁屏先进内核。信号要等下一拍心思看过才轮得到 mod。
    app.feed(vec![Event::Lifecycle {
        what: Lifecycle::Lock,
        now: app.clock.unix(),
    }])
    .unwrap();
    assert!(app.memory_without_brain.notes.is_empty());
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    let notes = &app.memory_without_brain.notes;
    assert!(
        notes.contains(&"看见 presence".to_string())
            && notes.contains(&"看见 session:lock".to_string()),
        "{notes:?}"
    );
    // 取走的只有心思看过的那一段：下一拍不再重复通知。
    clear_memory(&mut app);
    app.step(&rx, &mut last_tick).unwrap();
    assert!(
        app.memory_without_brain.notes.is_empty(),
        "{:?}",
        app.memory_without_brain.notes
    );
    clean(&root);
}

#[test]
fn timers_tools_and_queued_speech_go_through_the_host() {
    let root = mods_dir("timers");
    write_mod(
        &root,
        "ticker",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.every(1, function()
            voocat.say("整点喵一声")
        end)
        voocat.tool {
            name = "cheer",
            description = "给主人打气",
            parameters = { type = "object", properties = { who = { type = "string" } } },
            run = function(args)
                voocat.say((args.who or "主人") .. " 加油")
            end,
        }
        "#,
    );
    let (mut app, rx) = app_with_mods(&root);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    app.sync_mod_context();
    // 工具进了大模型的工具表，名字带 mod 前缀，排在自带的后面。
    let names = app.brain.as_ref().unwrap().tool_names();
    assert_eq!(names.last().map(String::as_str), Some("ticker__cheer"));
    assert!(names.contains(&"stretch".to_string()), "{names:?}");
    assert!(app.tool_exists("ticker__cheer"));
    assert!(app.tool_exists("set_reminder"));
    assert!(!app.tool_exists("ticker__nope"));
    assert!(!app.tool_exists("ghost__nope"), "没装的 mod 不算调得到");
    // sim-tool 与大模型调用走同一条路。没给参数时工具体里拿到的是空表，不该报错。
    for args in [json!({"who": "主人"}), json!(null)] {
        clear_bubble(&mut app);
        let reply = handle(
            &mut app,
            Control::SimTool {
                name: "ticker__cheer".into(),
                args,
            },
        );
        assert_eq!(reply, json!({"ok": true, "intents": 1}), "{reply}");
        assert_eq!(app.world.speech(app.clock.mono()), Some("主人 加油"));
    }
    // 猫正说着一句长话，气泡没空：过了一分钟定时器到点，这句排上队，不顶掉正在说的。
    app.world.say("主人正在跟猫说话", app.clock.mono(), 600_000);
    app.clock = app.clock.clone().aged(MonoMs(61_000));
    app.mod_timers(app.clock.mono());
    assert_eq!(app.world.speech(app.clock.mono()), Some("主人正在跟猫说话"));
    assert!(app.mods.queued().contains(&"整点喵一声".to_string()));
    // 隔不到一秒不再看定时器。
    app.mods.set_last_timer_poll(app.clock.mono());
    app.clock = app.clock.clone().aged(MonoMs(500));
    app.mod_timers(app.clock.mono());
    // 那句说完了才轮到它，由主循环每拍放出来。
    clear_bubble(&mut app);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.speech(app.clock.mono()), Some("整点喵一声"));
    assert!(app.mods.queued().is_empty());
    clean(&root);
}

#[test]
fn queued_mod_speech_is_capped() {
    let root = mods_dir("cap");
    write_mod(
        &root,
        "chatter",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("signal", function(sig)
            for i = 1, 6 do voocat.say("第 " .. i .. " 句") end
        end)
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    // 猫正说着一句长话。
    app.world.say("主人在跟我说话", app.clock.mono(), 600_000);
    app.mod_signal(&Signal::Booted);
    // 最多排四句，多出来的丢掉。
    assert_eq!(app.mods.queued().len(), 4);
    assert_eq!(app.world.speech(app.clock.mono()), Some("主人在跟我说话"));
    for want in ["第 1 句", "第 2 句", "第 3 句", "第 4 句"] {
        clear_bubble(&mut app);
        app.flush_mod_speech();
        assert_eq!(app.world.speech(app.clock.mono()), Some(want));
    }
    clear_bubble(&mut app);
    app.flush_mod_speech();
    assert_eq!(app.world.speech(app.clock.mono()), None);
    clean(&root);
}
