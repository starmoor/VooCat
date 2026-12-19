//! mod 工具线补充测试：无 mod 实例空操作保护与 mod 读取猫咪现状快照及权限校验。

use serde_json::json;
use whisker_core::{effect::Effect, mind::Reason, perceive::Signal};

use super::super::mods::{app_with_mods, clean, mods_dir, write_mod};
use super::super::*;
use crate::runtime::control::{Control, handle};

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
