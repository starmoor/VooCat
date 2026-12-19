//! 运行时 mod 熔断停用、隐私/退场发言门控与外部移除告警测试。

use serde_json::json;
use whisker_core::{event::Event, time::MonoMs};

use super::super::super::*;
use super::super::{app_with_mods, clean, mods_dir, write_mod};
use crate::runtime::{
    brain::{Brain, Memory},
    control::{Control, handle},
    mods::Mods,
};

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
