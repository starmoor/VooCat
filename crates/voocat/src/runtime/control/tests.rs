//! 控制协议解析与分发的单元测试。

use super::*;
use crate::runtime::tests::{app, monitors};
use whisker_core::perceive::Presence;
use whisker_core::time::UnixMs;

#[test]
fn malformed_requests_carry_a_reason() {
    assert!(parse("not json").unwrap_err().contains("JSON"));
    assert!(parse("42").unwrap_err().contains("cmd"));
    assert!(parse(r#"{"cmd":"nope"}"#).unwrap_err().contains("未知命令"));
    assert!(
        parse(r#"{"cmd":"sim-cursor","x":1}"#)
            .unwrap_err()
            .contains("需要 y")
    );
    assert!(
        parse(r#"{"cmd":"sim-cursor","x":4294967296,"y":0}"#)
            .unwrap_err()
            .contains("超出范围")
    );
    assert!(
        parse(r#"{"cmd":"sim-drag","dx":3000000000}"#)
            .unwrap_err()
            .contains("超出范围")
    );
    assert!(matches!(
        parse(r#"{"cmd":"shot","padding":-9}"#),
        Ok(Control::Shot { padding: 0, .. })
    ));
    // 时区偏移超出 i32 报错，不截断。
    assert!(
        parse(r#"{"cmd":"sim-clock","offset_secs":4294967296}"#)
            .unwrap_err()
            .contains("超出范围")
    );
    assert!(matches!(
        parse(r#"{"cmd":"sim-clock","offset_secs":-3600}"#),
        Ok(Control::SimClock {
            offset_secs: -3600,
            secs: 600
        })
    ));
    // sim-tool 不给参数当空表，给了就得是对象。
    assert!(matches!(
        parse(r#"{"cmd":"sim-tool","name":"stretch"}"#),
        Ok(Control::SimTool { ref name, .. }) if name == "stretch"
    ));
    assert!(
        parse(r#"{"cmd":"sim-tool","name":"x","args":[1]}"#)
            .unwrap_err()
            .contains("JSON 对象")
    );
    assert!(parse(r#"{"cmd":"sim-tool"}"#).unwrap_err().contains("name"));
    // 帮助里写着 boot，这里就得认；回拨最多七天，再大也不会把墙钟减到溢出。
    const WEEK_MS: u64 = 7 * 86_400_000;
    assert!(matches!(
        parse(r#"{"cmd":"sim-session","what":"boot"}"#),
        Ok(Control::SimSession {
            what: Lifecycle::Boot,
            ago_ms: 0
        })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-session","what":"lock","ago_ms":18446744073709551615}"#),
        Ok(Control::SimSession {
            what: Lifecycle::Lock,
            ago_ms: WEEK_MS
        })
    ));
}

#[test]
fn sim_session_backdates_without_underflow() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    // 回拨得比墙钟本身还久，事件时刻停在零点，不回绕成一个遥远的未来。
    let reply = handle(
        &mut app,
        Control::SimSession {
            what: Lifecycle::Suspend,
            ago_ms: u64::MAX,
        },
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let perception = app.world.perception();
    assert_eq!(perception.presence, Presence::Away);
    assert_eq!(perception.presence_since, UnixMs(0));
}

#[test]
fn sim_drag_steps_add_up_for_negative_and_huge_deltas() {
    // 缩放成 1 倍、主屏 1920×1040，整窗 192×288，窗口夹在 (0..1728, 0..752)。
    for (dx, dy, want) in [
        (-7, -13, (493, 487)),
        (25, -100, (525, 400)),
        (i32::MIN, i32::MAX, (0, 752)),
        (214_000_000, -214_000_000, (1728, 0)),
    ] {
        let (mut app, _rx) = app(monitors(), Point::new(500, 500), None);
        let reply = handle(&mut app, Control::SimDrag { dx, dy, hold_ms: 0 });
        assert_eq!(reply["ok"], true, "{dx},{dy}: {reply}");
        assert_eq!(
            (reply["x"].as_i64(), reply["y"].as_i64()),
            (Some(i64::from(want.0)), Some(i64::from(want.1))),
            "{dx},{dy}"
        );
    }
}

#[test]
fn clip_intersects_and_drops_the_empty_rest() {
    assert_eq!(
        clip(Rect::new(0, 0, 10, 10), Rect::new(5, 5, 10, 10)),
        Some(Rect::new(5, 5, 5, 5))
    );
    assert_eq!(
        clip(Rect::new(0, 0, 10, 10), Rect::new(10, 0, 10, 10)),
        None
    );
}

#[test]
fn chat_is_trimmed_capped_and_needs_a_brain() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let parsed = parse(r#"{"cmd":"chat","text":"  你好呀  "}"#).unwrap();
    assert!(matches!(parsed, Control::Chat { ref text } if text == "你好呀"));
    let long = "喵".repeat(MAX_CHAT_CHARS + 1);
    let err = parse(&format!(r#"{{"cmd":"chat","text":"{long}"}}"#)).unwrap_err();
    assert!(err.contains("话太长了"), "{err}");
    // 没配大模型时明确说原因，不是悄悄没反应。
    let reply = handle(
        &mut app,
        Control::Chat {
            text: "你好呀".into(),
        },
    );
    assert_eq!(reply["ok"], false);
    assert!(reply["error"].as_str().unwrap().contains("没配大模型"));
}

#[test]
fn sim_password_parses_and_drives_cover_phase() {
    assert!(
        parse(r#"{"cmd":"sim-password"}"#)
            .unwrap_err()
            .contains("on")
    );
    assert!(
        parse(r#"{"cmd":"sim-password","on":"yes"}"#)
            .unwrap_err()
            .contains("on")
    );
    assert!(matches!(
        parse(r#"{"cmd":"sim-password","on":true}"#),
        Ok(Control::SimPassword { on: true })
    ));
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let on_reply = handle(&mut app, Control::SimPassword { on: true });
    assert_eq!(on_reply["ok"], true, "{on_reply}");
    assert_eq!(on_reply["password_focus"], true);
    assert_eq!(on_reply["cover_phase"], "捂眼");
    assert!(app.world.perception().password_focus);
    let off_reply = handle(&mut app, Control::SimPassword { on: false });
    assert_eq!(off_reply["ok"], true, "{off_reply}");
    assert_eq!(off_reply["password_focus"], false);
    assert_eq!(off_reply["cover_phase"], "偷瞄");
    assert!(!app.world.perception().password_focus);
}

#[test]
fn sim_drag_hold_ms_and_sim_micro_work() {
    use whisker_core::behavior::{Behavior, MicroId};

    assert!(matches!(
        parse(r#"{"cmd":"sim-drag","dx":2,"dy":-4,"hold_ms":99999}"#),
        Ok(Control::SimDrag {
            dx: 2,
            dy: -4,
            hold_ms: 30_000
        })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-micro","id":"ear-twitch","variant":1}"#),
        Ok(Control::SimMicro {
            id: MicroId::EarTwitch,
            variant: Some(1)
        })
    ));
    assert!(
        parse(r#"{"cmd":"sim-micro","id":"nope"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(500, 500), None);
    let ok_idle = handle(
        &mut app,
        Control::SimMicro {
            id: MicroId::EarTwitch,
            variant: None,
        },
    );
    assert_eq!(ok_idle["ok"], true, "{ok_idle}");
    assert_eq!(ok_idle["micro"], "ear_twitch");

    let bad_idle = handle(
        &mut app,
        Control::SimMicro {
            id: MicroId::ScruffStruggle,
            variant: None,
        },
    );
    assert_eq!(bad_idle["ok"], false, "{bad_idle}");
    assert!(bad_idle["error"].as_str().unwrap().contains("不支持"));

    let held = handle(
        &mut app,
        Control::SimDrag {
            dx: 10,
            dy: -80,
            hold_ms: 500,
        },
    );
    assert_eq!(held["ok"], true, "{held}");
    assert_eq!(held["holding_ms"], 500);
    assert!(app.pending_drag_release.is_some());
    assert_eq!(app.world.behavior(), Behavior::Held);

    let ok_held = handle(
        &mut app,
        Control::SimMicro {
            id: MicroId::ScruffStruggle,
            variant: Some(0),
        },
    );
    assert_eq!(ok_held["ok"], true, "{ok_held}");

    let released = handle(&mut app, Control::SimRelease);
    assert_eq!(released["ok"], true, "{released}");
    assert!(app.pending_drag_release.is_none());
    assert_ne!(app.world.behavior(), Behavior::Held);
}

#[test]
fn sim_laser_parses_and_drives_world_laser_mode() {
    assert!(
        parse(r#"{"cmd":"sim-laser"}"#)
            .unwrap_err()
            .contains("action")
    );
    assert!(
        parse(r#"{"cmd":"sim-laser","action":"bogus"}"#)
            .unwrap_err()
            .contains("action")
    );
    assert!(matches!(
        parse(r#"{"cmd":"sim-laser","action":"on"}"#),
        Ok(Control::SimLaser(laser::LaserAction::On))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-laser","action":"off"}"#),
        Ok(Control::SimLaser(laser::LaserAction::Off))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-laser","action":"status"}"#),
        Ok(Control::SimLaser(laser::LaserAction::Status))
    ));

    let (mut app, _rx) = app(monitors(), Point::new(500, 752), None);
    let on = handle(&mut app, Control::SimLaser(laser::LaserAction::On));
    assert_eq!(on["ok"], true, "{on}");
    assert_eq!(on["laser"]["active"], true);
    assert_eq!(on["laser"]["phase"], "stalk");
    assert!(app.world.laser_active());

    let status = handle(&mut app, Control::SimLaser(laser::LaserAction::Status));
    assert_eq!(status["ok"], true, "{status}");
    assert_eq!(status["laser"]["active"], true);
    assert_eq!(status["laser"]["pounce_count"], 0);

    let off = handle(&mut app, Control::SimLaser(laser::LaserAction::Off));
    assert_eq!(off["ok"], true, "{off}");
    assert_eq!(off["laser"]["active"], false);
    assert_eq!(off["laser"]["phase"], "inactive");
    assert!(!app.world.laser_active());
}

#[test]
fn sim_peek_box_parses_and_drives_world_peek_box() {
    assert!(
        parse(r#"{"cmd":"sim-peek-box"}"#)
            .unwrap_err()
            .contains("action")
    );
    assert!(
        parse(r#"{"cmd":"sim-peek-box","action":"bogus"}"#)
            .unwrap_err()
            .contains("action")
    );
    assert!(matches!(
        parse(r#"{"cmd":"sim-peek-box","action":"start"}"#),
        Ok(Control::SimPeekBox(peek_box::PeekBoxAction::Start))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-peek-box","action":"swat"}"#),
        Ok(Control::SimPeekBox(peek_box::PeekBoxAction::Swat))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-peek-box","action":"pop"}"#),
        Ok(Control::SimPeekBox(peek_box::PeekBoxAction::Pop))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-peek-box","action":"stop"}"#),
        Ok(Control::SimPeekBox(peek_box::PeekBoxAction::Stop))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-peek-box","action":"status"}"#),
        Ok(Control::SimPeekBox(peek_box::PeekBoxAction::Status))
    ));

    let (mut app, _rx) = app(monitors(), Point::new(500, 752), None);
    let started = handle(
        &mut app,
        Control::SimPeekBox(peek_box::PeekBoxAction::Start),
    );
    assert_eq!(started["ok"], true, "{started}");
    assert_eq!(started["peek_box"]["active"], true);
    assert_eq!(started["peek_box"]["stage"], "hide");

    let swatted = handle(&mut app, Control::SimPeekBox(peek_box::PeekBoxAction::Swat));
    assert_eq!(swatted["ok"], true, "{swatted}");
    assert_eq!(swatted["peek_box"]["stage"], "swat");
    assert_eq!(swatted["peek_box"]["swat_count"], 1);

    let popped = handle(&mut app, Control::SimPeekBox(peek_box::PeekBoxAction::Pop));
    assert_eq!(popped["ok"], true, "{popped}");
    assert_eq!(popped["peek_box"]["stage"], "pop");

    let stopped = handle(&mut app, Control::SimPeekBox(peek_box::PeekBoxAction::Stop));
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert_eq!(stopped["peek_box"]["active"], false);
    assert_eq!(stopped["peek_box"]["stage"], "inactive");
}

mod commands;
mod commands_features;
mod timer_pedometer;
mod water_bowl_todo;
