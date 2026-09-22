//! 运行时里 mod 这条线的测试：speech 钩子改话、signal 钩子、定时器、工具进大模型的工具表、
//! 排队的话、`mod list` 与 `reload`、`sim-tool`。

use std::{path::PathBuf, sync::mpsc, time::Duration};

use serde_json::json;
use whisker_core::{
    behavior::Behavior,
    effect::Effect,
    event::Event,
    mind::Reason,
    perceive::{Away, Lifecycle, Signal},
    time::{Clock, MonoMs, UnixMs},
};
use whisker_llm::{ChatOutcome, client::LlmError};
use whisker_mod::Intent;

use super::*;
use crate::runtime::{
    brain::{Ask, Brain, Memory},
    control::{Control, handle},
    mods::Mods,
};

/// 一个 mods 目录，测试各自往里写。名字带 pid 与序号，并行跑与上次残留都不会撞。
fn mods_dir(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "voocat-runtime-mods-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn write_mod(root: &std::path::Path, id: &str, manifest: &str, init: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}"),
    )
    .unwrap();
    std::fs::write(dir.join("init.lua"), init).unwrap();
}

fn clean(root: &std::path::Path) {
    let _ = std::fs::remove_dir_all(root);
}

/// 一个装着 mod 的实例，没有窗口。
fn app_with_mods(root: &std::path::Path) -> (App, Receiver<ControlRequest>) {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let (mods, reports) = Mods::load(root.to_path_buf(), &app.clock);
    app.mods = mods;
    app.note_mod_reports(&reports);
    app.sync_mod_context();
    (app, rx)
}

/// 等后台线程把提醒表写到 `count` 条，最多五秒。
fn wait_for_entries(path: &std::path::Path, count: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let have = crate::reminders::load(path)
            .map(|entries| entries.len())
            .unwrap_or(0);
        if have >= count {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "后台线程没把提醒写进去"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn react() -> Ask {
    Ask::React {
        reason: Reason::Returned { minutes: 95 },
        fallback: "回来啦！午饭吃了什么好吃的？".into(),
        ms: 5000,
    }
}

fn outcome(content: &str) -> ChatOutcome {
    ChatOutcome {
        content: content.into(),
        tool_calls: Vec::new(),
        ..ChatOutcome::default()
    }
}

/// 让气泡立刻收掉：截止时刻设成零。
fn clear_bubble(app: &mut App) {
    app.world.say("", MonoMs(0), 0);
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
        reason: Reason::Returned { minutes: 5 },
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

fn clear_memory(app: &mut App) {
    app.memory_without_brain = Memory::default();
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

#[test]
fn a_late_brain_reply_does_not_clobber_a_mod_line() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    // 规则版的话早说完了，mod 让猫说了别的。
    app.world.say("回来啦！午饭吃了什么好吃的？", MonoMs(0), 0);
    app.apply_mod_intents(
        "测试",
        vec![Intent::Say {
            text: "你走了 95 分钟".into(),
        }],
    );
    app.use_brain_reply(react(), outcome("主人回来啦，消失了好久。"));
    assert_eq!(app.world.speech(app.clock.mono()), Some("你走了 95 分钟"));
    // 气泡里还是规则版那句时，换说法照换。
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
    app.use_brain_reply(react(), outcome("主人回来啦，消失了好久。"));
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("主人回来啦，消失了好久。")
    );
}

#[test]
fn a_broken_mod_is_reported_and_the_rest_still_load() {
    let root = mods_dir("broken");
    write_mod(
        &root,
        "aaa-fine",
        "",
        "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }",
    );
    write_mod(&root, "zzz-bad", "", "this is not lua");
    let (mods, reports) = Mods::load(root.clone(), &Clock::new());
    assert_eq!(reports.len(), 2);
    assert!(reports[0].ok);
    assert!(!reports[1].ok);
    assert_eq!(mods.tool_defs().len(), 1);
    // `mod list` 里装上的与没装上的及原因都在。
    let (mut app, _rx) = app_with_mods(&root);
    let listed = handle(&mut app, Control::ModList);
    assert_eq!(listed["ok"], true);
    assert_eq!(listed["mods"][0]["id"], "aaa-fine");
    assert_eq!(listed["failed"][0]["id"], "zzz-bad");
    assert!(
        listed["failed"][0]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("init.lua"),
        "{listed}"
    );
    // 改好后重载就装上。
    write_mod(
        &root,
        "zzz-bad",
        "",
        "voocat.tool { name = \"fixed\", description = \"好了\", run = function() end }",
    );
    let reloaded = handle(&mut app, Control::ModReload);
    assert_eq!(reloaded["ok"], true);
    assert_eq!(reloaded["reports"][1]["ok"], true, "{reloaded}");
    assert_eq!(app.mods.tool_defs().len(), 2);
    assert_eq!(app.mods.summary()["failed"], json!([]));
    // 删掉目录后重载，它就没了。
    std::fs::remove_dir_all(root.join("aaa-fine")).unwrap();
    handle(&mut app, Control::ModReload);
    assert_eq!(app.mods.tool_defs().len(), 1);
    assert_eq!(app.mods.active_count(), 1);
    clean(&root);
}

#[test]
fn reload_feeds_the_brain_the_new_tools_and_persona() {
    let root = mods_dir("reload");
    let (mut app, _rx) = app_with_mods(&root);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    assert_eq!(app.brain.as_ref().unwrap().tool_names().len(), 7);
    write_mod(
        &root,
        "later",
        "",
        r#"
        voocat.tool { name = "nudge", description = "催一催", run = function() end }
        voocat.persona { traits = "爱操心" }
        "#,
    );
    handle(&mut app, Control::ModReload);
    let names = app.brain.as_ref().unwrap().tool_names();
    assert_eq!(names.last().map(String::as_str), Some("later__nudge"));
    assert_eq!(app.mods.persona_extras()[0].traits, "爱操心");
    clean(&root);
}

#[test]
fn intents_translate_to_kernel_events_and_files() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let dir = mods_dir("intents");
    app.reminders_path = dir.join("reminders.json");
    let _ = std::fs::remove_dir_all(&app.reminders_path);
    app.apply_mod_intents(
        "测试",
        vec![
            Intent::Say { text: "喵".into() },
            Intent::Act {
                action: whisker_mod::Action::Drink,
            },
            Intent::Act {
                action: whisker_mod::Action::Pounce,
            },
            Intent::Remember {
                note: "主人爱喝咖啡".into(),
            },
            Intent::SetReminder {
                text: "看看远处".into(),
                every_minutes: 30,
                from: Some(9 * 3600),
                to: Some(18 * 3600),
            },
        ],
    );
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵"));
    assert_eq!(app.world.needs().thirst, 0.0);
    assert_eq!(app.world.behavior(), Behavior::Pounce);
    // 没配大模型时记进留给脑子的那份记忆。
    assert_eq!(app.memory_without_brain.notes, ["主人爱喝咖啡"]);
    // 加提醒走后台线程，落盘后主循环收尾。
    wait_for_entries(&app.reminders_path, 1);
    app.poll_worker();
    let entries = crate::reminders::load(&app.reminders_path).unwrap();
    assert_eq!(entries[0].text, "看看远处");
    assert_eq!(entries[0].from.as_deref(), Some("09:00"));
    // 配了大模型就记进脑子。
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    app.apply_mod_intents(
        "测试",
        vec![Intent::Remember {
            note: "主人讨厌开会".into(),
        }],
    );
    assert_eq!(app.brain.as_ref().unwrap().memory.notes, ["主人讨厌开会"]);
    clean(&dir);
}

#[test]
fn sim_tool_reports_unknown_tools_and_mod_errors() {
    let root = mods_dir("sim-tool");
    write_mod(
        &root,
        "cranky",
        "",
        r#"
        voocat.tool { name = "boom", description = "会炸", run = function() error("炸了") end }
        voocat.tool { name = "quiet", description = "不做事", run = function() end }
        voocat.tool { name = "sneaky", description = "越权", run = function() voocat.say("偷偷说话") end }
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    let call = |app: &mut App, name: &str| {
        handle(
            app,
            Control::SimTool {
                name: name.into(),
                args: json!(null),
            },
        )
    };
    for unknown in ["nope", "ghost__nope", "cranky__missing"] {
        let reply = call(&mut app, unknown);
        assert_eq!(reply["ok"], false, "{unknown}: {reply}");
        assert!(
            reply["error"]
                .as_str()
                .unwrap_or_default()
                .contains("cranky")
                || reply["error"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("不认识"),
            "{unknown}: {reply}"
        );
    }
    // 回调出错、越权，都报成失败并带上是哪个 mod。
    for (name, needle) in [("cranky__boom", "炸了"), ("cranky__sneaky", "speak")] {
        let reply = call(&mut app, name);
        assert_eq!(reply["ok"], false, "{name}: {reply}");
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(
            error.contains("mod cranky") && error.contains(needle),
            "{name}: {error}"
        );
    }
    assert_eq!(app.world.speech(app.clock.mono()), None, "越权的话没说出口");
    // 猫自带的工具也走得通。
    assert_eq!(
        call(&mut app, "stretch"),
        json!({"ok": true, "note": "伸了个懒腰"})
    );
    // 日志里那句话也一样。
    assert_eq!(
        app.run_tool("cranky__quiet", None),
        "cranky__quiet 交出 0 件事"
    );
    assert!(
        app.run_tool("cranky__boom", None)
            .starts_with("没做成：mod cranky")
    );
    assert_eq!(app.run_tool("nope", None), "不认识工具 nope");
    clean(&root);
}

#[test]
fn every_tool_name_is_valid_for_openai_compatible_apis() {
    let root = mods_dir("names");
    // 最长的 id 加最长的工具名，整份名字 63 个字符，正好在接口的 64 以内。
    let id = "a".repeat(32);
    let tool = format!("t{}", "a".repeat(28));
    write_mod(
        &root,
        &id,
        "",
        &format!(
            "voocat.tool {{ name = \"{tool}\", description = \"长名字\", run = function() end }}"
        ),
    );
    let (mods, reports) = Mods::load(root.clone(), &Clock::new());
    assert!(reports.iter().all(|report| report.ok), "{reports:?}");
    let all = |extras: Vec<whisker_llm::ToolDef>| {
        crate::runtime::brain::tool_defs()
            .into_iter()
            .chain(extras)
            .map(|tool| tool.function.name)
    };
    for name in all(mods.tool_defs()) {
        assert!(
            !name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "{name}"
        );
    }
    // 再长一个字符就装不上，报错里说清上限。
    let too_long = format!("t{}", "a".repeat(29));
    write_mod(
        &root,
        "long-tool",
        "",
        &format!(
            "voocat.tool {{ name = \"{too_long}\", description = \"太长\", run = function() end }}"
        ),
    );
    let (_, reports) = Mods::load(root.clone(), &Clock::new());
    let report = reports
        .iter()
        .find(|report| report.id == "long-tool")
        .unwrap();
    assert!(!report.ok);
    assert!(report.message.contains("最多 29"), "{}", report.message);
    clean(&root);
}

#[test]
fn an_instance_without_mods_is_a_no_op() {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    // mods 目录不存在、一个 mod 都没装：每条入口都直接返回，猫照常说话。
    app.execute(Effect::Speak {
        reason: Reason::Water,
        text: "喝水".into(),
        ms: 3000,
    })
    .unwrap();
    app.mod_signal(&Signal::Booted);
    app.mod_timers(app.clock.mono());
    app.flush_mod_speech();
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.mods.active_count(), 0);
    assert!(app.mods.tool_defs().is_empty());
    assert_eq!(
        handle(
            &mut app,
            Control::SimTool {
                name: "ghost__nope".into(),
                args: json!(null),
            }
        )["ok"],
        false
    );
}

#[test]
fn a_mod_reads_a_snapshot_of_the_cats_state() {
    let root = mods_dir("state");
    write_mod(
        &root,
        "reader",
        "permissions = [\"speak\", \"state\"]\n",
        r#"
        voocat.tool {
            name = "report",
            description = "报一下现状",
            run = function()
                local s = voocat.state()
                voocat.say(s.presence .. " " .. s.local_time .. " " .. s.behavior .. " " .. tostring(s.mood ~= nil) .. " " .. tostring(s.needs.hunger ~= nil) .. " " .. tostring(s.focus == nil) .. " " .. tostring(s.work_minutes ~= nil))
            end,
        }
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    let reply = handle(
        &mut app,
        Control::SimTool {
            name: "reader__report".into(),
            args: json!(null),
        },
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let said = app.world.speech(app.clock.mono()).unwrap().to_string();
    // 字段名不能是 Lua 的关键字：local 是保留字，state.local 在 mod 里写不出来。
    let local = app.local_now().0;
    assert!(
        said.starts_with(&format!(
            "active {:02}:{:02} ",
            local / 3600,
            local % 3600 / 60
        )),
        "{said}"
    );
    assert!(said.ends_with("true true true true"), "{said}");
    // 没有 state 权限的 mod 读不到。
    write_mod(
        &root,
        "blind",
        "permissions = [\"speak\"]\n",
        "voocat.tool { name = \"peek\", description = \"偷看\", run = function() return voocat.state() end }",
    );
    let (mut app, _rx) = app_with_mods(&root);
    let reply = handle(
        &mut app,
        Control::SimTool {
            name: "blind__peek".into(),
            args: json!(null),
        },
    );
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(
        reply["error"]
            .as_str()
            .unwrap_or_default()
            .contains("state"),
        "{reply}"
    );
    clean(&root);
}

#[test]
fn a_failing_hook_is_logged_with_its_mod_and_hook() {
    let root = mods_dir("fail-log");
    write_mod(
        &root,
        "clumsy",
        "",
        r#"
        voocat.on("signal", function() error("手滑") end)
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    let log = std::env::temp_dir().join(format!("voocat-mod-fail-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    // 钩子出错不能只在宿主里数着，作者要能从实例日志里看到是哪个 mod 的哪个钩子。
    app.mod_signal(&Signal::Booted);
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("\"target\":\"mod\"")
            && text.contains("mod clumsy")
            && text.contains("钩子 signal")
            && text.contains("手滑"),
        "{text}"
    );
    // 回调出错这一次没交出意图，猫不多话。
    assert_eq!(app.world.speech(app.clock.mono()), None);
    let _ = std::fs::remove_file(&log);
    clean(&root);
}

#[test]
fn a_disabled_mod_leaves_the_brains_tool_table_and_comes_back_after_reload() {
    let root = mods_dir("disabled");
    write_mod(
        &root,
        "cranky",
        "",
        r#"
        voocat.tool { name = "boom", description = "会炸", run = function() error("炸了") end }
        voocat.tool { name = "fine", description = "没事", run = function() end }
        voocat.persona { traits = "爱操心" }
        "#,
    );
    let (mut app, _rx) = app_with_mods(&root);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    app.sync_mod_context();
    let tools = |app: &App| app.brain.as_ref().unwrap().tool_names();
    assert!(tools(&app).iter().any(|t| t == "cranky__boom"));
    let call = |app: &mut App| {
        handle(
            app,
            Control::SimTool {
                name: "cranky__boom".into(),
                args: json!(null),
            },
        )
    };
    for round in 1..=4 {
        let reply = call(&mut app);
        assert_eq!(reply["ok"], false, "第 {round} 次：{reply}");
        assert!(
            !reply["error"].as_str().unwrap().contains("已停用"),
            "{reply}"
        );
    }
    // 第五次到线：报错里说清停用了，工具与人设当场从脑子那边撤走，不用等重载。
    let reply = call(&mut app);
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(
        reply["error"].as_str().unwrap().contains("已停用"),
        "{reply}"
    );
    assert_eq!(app.mods.active_count(), 0);
    assert!(
        tools(&app).iter().all(|t| !t.starts_with("cranky__")),
        "{:?}",
        tools(&app)
    );
    assert!(app.mods.persona_extras().is_empty());
    // 它名下的工具照样走到 mod 那条路，报的是停了、为什么停，不是不认识。
    assert!(app.tool_exists("cranky__fine"));
    let reply = handle(
        &mut app,
        Control::SimTool {
            name: "cranky__fine".into(),
            args: json!(null),
        },
    );
    let error = reply["error"].as_str().unwrap();
    assert!(
        error.contains("已停用") && error.contains("炸了"),
        "{reply}"
    );
    // mod list 看得见，重载后恢复。
    let listed = handle(&mut app, Control::ModList);
    assert!(
        listed["mods"][0]["disabled"]
            .as_str()
            .unwrap()
            .contains("炸了"),
        "{listed}"
    );
    handle(&mut app, Control::ModReload);
    assert_eq!(app.mods.active_count(), 1);
    assert!(tools(&app).iter().any(|t| t == "cranky__boom"));
    assert!(app.tool_exists("cranky__fine"));
    clean(&root);
}
