//! 运行时 mod 装载、重载、错误日志、熔断停用与隐私退场门控测试。

use serde_json::json;
use whisker_core::{
    event::Event,
    mind::{Back, Reason},
    perceive::Signal,
    time::{Clock, MonoMs},
};
use whisker_llm::ChatOutcome;
use whisker_mod::Intent;

use super::super::*;
use super::{app_with_mods, clean, mods_dir, write_mod};
use crate::runtime::{
    brain::{Ask, Brain, Memory},
    control::{Control, handle},
    mods::Mods,
};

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

fn outcome(content: &str) -> ChatOutcome {
    ChatOutcome {
        content: content.into(),
        tool_calls: Vec::new(),
        ..ChatOutcome::default()
    }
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
    let (mods, reports) = Mods::load_disk(root.clone(), &Clock::new());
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
    assert_eq!(
        app.brain.as_ref().unwrap().tool_names().len(),
        crate::runtime::driver::BUILTIN_TOOLS.len()
    );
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

#[test]
fn mod_speech_and_queue_respect_privacy_and_depart_gates() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let t = app.clock.mono();
    app.world.handle(Event::PasswordFocus {
        focused: true,
        now: t,
    });
    app.say_from_mod("保密期排队".into(), "test");
    assert!(app.world.speech(t).is_none());
    assert_eq!(app.mods.queued_speech.len(), 1);
    app.flush_mod_speech();
    assert_eq!(app.mods.queued_speech.len(), 1);

    app.world.handle(Event::PasswordFocus {
        focused: false,
        now: MonoMs(t.0 + 10),
    });
    app.world.handle(Event::Menu {
        item: whisker_core::world::MENU_QUIT,
        now: MonoMs(t.0 + 20),
    });
    assert!(app.world.is_departing());
    app.say_from_mod("退出期丢弃".into(), "test");
    assert_eq!(app.mods.queued_speech.len(), 1);
    app.flush_mod_speech();
    assert_eq!(app.mods.queued_speech.len(), 1);
}

#[test]
fn external_mod_removal_emits_single_warn_while_disabled_and_forgotten_stay_quiet() {
    let root = mods_dir("missing-warn");
    write_mod(&root, "vanish", "", "");
    write_mod(&root, "paused", "", "");
    write_mod(&root, "uninstalled", "", "");
    let log = std::env::temp_dir().join(format!(
        "voocat-mod-missing-warn-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&log);

    // 首次启动无历史记录：静默初始化，不告警。
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let (mods, reports) = Mods::load_disk(root.clone(), &app.clock);
    app.mods = mods;
    app.note_mod_reports(&reports);
    let init_text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!init_text.contains("疑似被外部移除"), "{init_text}");

    // vanish 被外部删除；paused 放了 .disabled 记号；uninstalled 正常调用 forget_known_enabled。
    std::fs::remove_dir_all(root.join("vanish")).unwrap();
    whisker_mod::ModHost::set_disabled(&root, "paused", true).unwrap();
    std::fs::remove_dir_all(root.join("paused")).unwrap();
    whisker_mod::ModHost::forget_known_enabled(&root, "uninstalled").unwrap();
    std::fs::remove_dir_all(root.join("uninstalled")).unwrap();

    handle(&mut app, Control::ModReload);
    let after_first = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after_first.contains("\"level\":\"warn\"") && after_first.contains("外部 mod vanish"),
        "{after_first}"
    );
    assert!(!after_first.contains("外部 mod paused"), "{after_first}");
    assert!(
        !after_first.contains("外部 mod uninstalled"),
        "{after_first}"
    );

    // 再次重载不应重复告警。
    let count_once = after_first.matches("外部 mod vanish").count();
    assert_eq!(count_once, 1);
    handle(&mut app, Control::ModReload);
    let after_second = std::fs::read_to_string(&log).unwrap_or_default();
    assert_eq!(after_second.matches("外部 mod vanish").count(), 1);

    let _ = std::fs::remove_file(&log);
    clean(&root);
}
