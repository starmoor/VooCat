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
fn every_control_cmd_arm_round_trips_through_parse() {
    use std::collections::BTreeSet;
    const SAMPLES: &[(&str, &str)] = &[
        ("status", r#"{"cmd":"status"}"#),
        ("stop", r#"{"cmd":"stop"}"#),
        ("frame", r#"{"cmd":"frame"}"#),
        ("dump-terrain", r#"{"cmd":"dump-terrain"}"#),
        ("shot", r#"{"cmd":"shot"}"#),
        ("sim-cursor", r#"{"cmd":"sim-cursor","x":10,"y":20}"#),
        ("sim-drag", r#"{"cmd":"sim-drag","dx":5,"dy":-3}"#),
        ("sim-release", r#"{"cmd":"sim-release"}"#),
        ("reload-reminders", r#"{"cmd":"reload-reminders"}"#),
        ("reload-settings", r#"{"cmd":"reload-settings"}"#),
        ("chat", r#"{"cmd":"chat","text":"你好"}"#),
        ("sim-say", r#"{"cmd":"sim-say","text":"喵"}"#),
        ("sim-action", r#"{"cmd":"sim-action","what":"pet"}"#),
        ("sim-focus", r#"{"cmd":"sim-focus","exe":"code.exe"}"#),
        ("sim-idle", r#"{"cmd":"sim-idle","ms":1000}"#),
        ("sim-clock", r#"{"cmd":"sim-clock","offset_secs":28800}"#),
        ("sim-session", r#"{"cmd":"sim-session","what":"lock"}"#),
        ("mod-list", r#"{"cmd":"mod-list"}"#),
        ("mod-reload", r#"{"cmd":"mod-reload"}"#),
        ("sim-tool", r#"{"cmd":"sim-tool","name":"stretch"}"#),
        ("sim-password", r#"{"cmd":"sim-password","on":true}"#),
        ("sim-windows", r#"{"cmd":"sim-windows","clear":true}"#),
        ("sim-jump", r#"{"cmd":"sim-jump"}"#),
        (
            "peer-ping",
            r#"{"cmd":"peer-ping","id":"cat-2","x":100,"y":200}"#,
        ),
        ("sim-onboard", r#"{"cmd":"sim-onboard"}"#),
        ("sim-text", r#"{"cmd":"sim-text","focus":true}"#),
        ("sim-call", r#"{"cmd":"sim-call","skip":true}"#),
        ("sim-micro", r#"{"cmd":"sim-micro","id":"ear_twitch"}"#),
        ("pomodoro", r#"{"cmd":"pomodoro","action":"status"}"#),
    ];

    let src = include_str!("parse.rs");
    let start = src.find("match cmd {").unwrap();
    let mut arms = BTreeSet::new();
    let mut depth = 0i32;
    for line in src[start..].lines() {
        let trimmed = line.trim();
        let before = depth;
        for ch in trimmed.chars() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if before == 1
            && let Some(rest) = trimmed.strip_prefix('"')
            && let Some((name, after)) = rest.split_once('"')
            && after.trim_start().starts_with("=>")
        {
            arms.insert(name.to_string());
        }
        if depth == 0 && before > 0 {
            break;
        }
    }

    let sample_names: BTreeSet<String> = SAMPLES.iter().map(|(k, _)| (*k).to_string()).collect();
    assert_eq!(
        arms, sample_names,
        "SAMPLES 与 parse.rs match cmd 分支不一致"
    );
    for (name, payload) in SAMPLES {
        assert!(parse(payload).is_ok(), "{name} 往返解析失败：{payload}");
    }
}

#[test]
fn sim_say_parses_and_applies_bubble_kind() {
    use whisker_core::behavior::SpeechKind;

    assert!(matches!(
        parse(r#"{"cmd":"sim-say","text":"吃药","kind":"ack"}"#),
        Ok(Control::SimSay {
            kind: SpeechKind::AckRequired,
            ..
        })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-say","text":"聊聊","kind":"interactive"}"#),
        Ok(Control::SimSay {
            kind: SpeechKind::Interactive,
            ..
        })
    ));
    assert!(
        parse(r#"{"cmd":"sim-say","text":"喵","kind":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let reply = handle(
        &mut app,
        Control::SimSay {
            text: "常驻提醒".into(),
            ms: 1000,
            kind: SpeechKind::AckRequired,
        },
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let later = MonoMs(app.clock.mono().0.saturating_add(99_999_999));
    assert_eq!(
        app.world.speech_bubble(later),
        Some(("常驻提醒", SpeechKind::AckRequired))
    );
    app.world.dismiss_bubble();
    assert_eq!(app.world.speech_bubble(later), None);
}

#[test]
fn pomodoro_control_contract_and_status_json_fields() {
    use whisker_core::pomodoro::PomodoroConfig;

    assert!(matches!(
        parse(r#"{"cmd":"pomodoro","action":"start"}"#),
        Ok(Control::Pomodoro(pomodoro::PomodoroAction::Start(
            PomodoroConfig {
                focus_mins: 25,
                break_mins: 5,
            }
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"pomodoro","action":"start","preset":"50/10"}"#),
        Ok(Control::Pomodoro(pomodoro::PomodoroAction::Start(
            PomodoroConfig {
                focus_mins: 50,
                break_mins: 10,
            }
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"pomodoro","action":"start","focus_mins":15,"break_mins":3}"#),
        Ok(Control::Pomodoro(pomodoro::PomodoroAction::Start(
            PomodoroConfig {
                focus_mins: 15,
                break_mins: 3,
            }
        )))
    ));
    assert!(
        parse(
            r#"{"cmd":"pomodoro","action":"start","preset":"25/5","focus_mins":15,"break_mins":3}"#
        )
        .unwrap_err()
        .contains("同时指定")
    );
    assert!(
        parse(r#"{"cmd":"pomodoro","action":"start","focus_mins":15}"#)
            .unwrap_err()
            .contains("同时提供")
    );
    assert!(
        parse(r#"{"cmd":"pomodoro","action":"start","preset":"99/9"}"#)
            .unwrap_err()
            .contains("25/5")
    );
    assert!(
        parse(r#"{"cmd":"pomodoro","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let idle_status = handle(&mut app, Control::Status);
    assert_eq!(idle_status["pomodoro"]["phase"], "idle");
    assert_eq!(idle_status["pomodoro"]["paused"], false);
    assert_eq!(idle_status["pomodoro"]["cycle"], 0);
    assert_eq!(idle_status["pomodoro"]["completed_cycles"], 0);
    assert_eq!(idle_status["pomodoro"]["remaining_ms"], 0);
    assert_eq!(idle_status["pomodoro"]["remaining_label"], "00:00");
    assert_eq!(idle_status["pomodoro"]["quiet_focus"], false);

    let started = handle(
        &mut app,
        Control::Pomodoro(pomodoro::PomodoroAction::Start(PomodoroConfig::new(25, 5))),
    );
    assert_eq!(started["ok"], true, "{started}");
    assert_eq!(started["pomodoro"]["phase"], "focus");
    assert_eq!(started["pomodoro"]["cycle"], 1);
    assert_eq!(started["pomodoro"]["remaining_label"], "25:00");
    assert_eq!(started["pomodoro"]["quiet_focus"], true);

    let paused = handle(&mut app, Control::Pomodoro(pomodoro::PomodoroAction::Pause));
    assert_eq!(paused["pomodoro"]["paused"], true);
    assert_eq!(paused["pomodoro"]["quiet_focus"], false);

    let resumed = handle(
        &mut app,
        Control::Pomodoro(pomodoro::PomodoroAction::Resume),
    );
    assert_eq!(resumed["pomodoro"]["paused"], false);
    assert_eq!(resumed["pomodoro"]["quiet_focus"], true);

    let skipped = handle(&mut app, Control::Pomodoro(pomodoro::PomodoroAction::Skip));
    assert_eq!(skipped["pomodoro"]["phase"], "break");
    assert_eq!(skipped["pomodoro"]["quiet_focus"], false);

    let status_during_break = handle(&mut app, Control::Status);
    assert_eq!(status_during_break["pomodoro"]["phase"], "break");
    assert_eq!(status_during_break["pomodoro"]["remaining_label"], "05:00");

    let stopped = handle(&mut app, Control::Pomodoro(pomodoro::PomodoroAction::Stop));
    assert_eq!(stopped["pomodoro"]["phase"], "idle");
    assert_eq!(stopped["pomodoro"]["quiet_focus"], false);
}
