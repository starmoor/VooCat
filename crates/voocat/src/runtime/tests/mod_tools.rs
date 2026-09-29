//! 运行时里 mod 这条线的测试里工具这部分：`sim-tool`、工具名、意图翻成内核事件、mod 读到的现状快照。助手在 `mods.rs`。

use serde_json::json;
use whisker_core::{
    behavior::Behavior, effect::Effect, mind::Reason, perceive::Signal, time::Clock,
};
use whisker_mod::Intent;

use super::mods::{app_with_mods, clean, mods_dir, wait_for_entries, write_mod};
use super::*;
use crate::runtime::{
    brain::{Brain, Memory},
    control::{Control, handle},
    mods::Mods,
};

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
    let (mods, reports) = Mods::load_disk(root.clone(), &Clock::new());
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
    let (_, reports) = Mods::load_disk(root.clone(), &Clock::new());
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
