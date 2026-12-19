//! 控制命令全分支往返解析、气泡类型与番茄钟状态契约单元测试。

use super::*;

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
        (
            "snooze-reminder",
            r#"{"cmd":"snooze-reminder","minutes":10}"#,
        ),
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
        ("sim-laser", r#"{"cmd":"sim-laser","action":"status"}"#),
        (
            "sim-peek-box",
            r#"{"cmd":"sim-peek-box","action":"status"}"#,
        ),
        ("sim-treat", r#"{"cmd":"sim-treat","action":"status"}"#),
        ("sim-yarn", r#"{"cmd":"sim-yarn","action":"status"}"#),
        ("sim-weather", r#"{"cmd":"sim-weather","action":"status"}"#),
        ("sim-env", r#"{"cmd":"sim-env","action":"status"}"#),
        ("sim-nest", r#"{"cmd":"sim-nest","action":"status"}"#),
        ("sim-pawprints", r#"{"cmd":"sim-pawprints"}"#),
        ("sim-skit", r#"{"cmd":"sim-skit","action":"status"}"#),
        ("sim-timer", r#"{"cmd":"sim-timer","action":"status"}"#),
        ("sim-pedometer", r#"{"cmd":"sim-pedometer"}"#),
    ];

    let src = include_str!("../parse.rs");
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

#[test]
fn sim_treat_control_contract_feeds_fish_tube_and_reports_status() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-treat","action":"fish"}"#),
        Ok(Control::SimTreat(treat::TreatAction::Fish))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-treat","action":"tube"}"#),
        Ok(Control::SimTreat(treat::TreatAction::Tube))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-treat","action":"status"}"#),
        Ok(Control::SimTreat(treat::TreatAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-treat","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let init = handle(&mut app, Control::SimTreat(treat::TreatAction::Status));
    assert_eq!(init["ok"], true, "{init}");
    assert_eq!(init["treat"]["active"], false);
    assert_eq!(init["treat"]["kind"], "none");
    assert_eq!(init["treat"]["fed_count"], 0);

    let fish = handle(&mut app, Control::SimTreat(treat::TreatAction::Fish));
    assert_eq!(fish["ok"], true, "{fish}");
    assert_eq!(fish["treat"]["active"], true);
    assert_eq!(fish["treat"]["kind"], "fish");
    assert_eq!(fish["treat"]["fed_count"], 1);

    let tube = handle(&mut app, Control::SimTreat(treat::TreatAction::Tube));
    assert_eq!(tube["ok"], true, "{tube}");
    assert_eq!(tube["treat"]["active"], true);
    assert_eq!(tube["treat"]["kind"], "tube");
    assert_eq!(tube["treat"]["fed_count"], 2);
}

#[test]
fn sim_yarn_control_contract_spawns_flicks_stops_and_reports_status() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-yarn","action":"spawn"}"#),
        Ok(Control::SimYarn(yarn::YarnAction::Spawn))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-yarn","action":"flick","vx":-420.5}"#),
        Ok(Control::SimYarn(yarn::YarnAction::Flick { vx: Some(v) })) if (v + 420.5).abs() < 1e-3
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-yarn","action":"stop"}"#),
        Ok(Control::SimYarn(yarn::YarnAction::Stop))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-yarn","action":"status"}"#),
        Ok(Control::SimYarn(yarn::YarnAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-yarn","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let init = handle(&mut app, Control::SimYarn(yarn::YarnAction::Status));
    assert_eq!(init["ok"], true, "{init}");
    assert_eq!(init["yarn"]["active"], false);

    let spawned = handle(&mut app, Control::SimYarn(yarn::YarnAction::Spawn));
    assert_eq!(spawned["ok"], true, "{spawned}");
    assert_eq!(spawned["yarn"]["active"], true);

    let flicked = handle(
        &mut app,
        Control::SimYarn(yarn::YarnAction::Flick { vx: Some(480.0) }),
    );
    assert_eq!(flicked["ok"], true, "{flicked}");
    assert_eq!(flicked["yarn"]["active"], true);
    assert!((flicked["yarn"]["vx"].as_f64().unwrap_or(0.0) - 480.0).abs() < 1e-3);

    let stopped = handle(&mut app, Control::SimYarn(yarn::YarnAction::Stop));
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert_eq!(stopped["yarn"]["active"], false);
}

#[test]
fn sim_weather_control_contract_switches_modes_and_reports_status() {
    use whisker_core::event::WeatherKind;

    assert!(matches!(
        parse(r#"{"cmd":"sim-weather","action":"rain"}"#),
        Ok(Control::SimWeather(weather::WeatherAction::Set(
            WeatherKind::Rain
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-weather","action":"snow"}"#),
        Ok(Control::SimWeather(weather::WeatherAction::Set(
            WeatherKind::Snow
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-weather","action":"leaves"}"#),
        Ok(Control::SimWeather(weather::WeatherAction::Set(
            WeatherKind::Leaves
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-weather","action":"sunbeam"}"#),
        Ok(Control::SimWeather(weather::WeatherAction::Set(
            WeatherKind::Sunbeam
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-weather","action":"clear"}"#),
        Ok(Control::SimWeather(weather::WeatherAction::Set(
            WeatherKind::Clear
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-weather","action":"status"}"#),
        Ok(Control::SimWeather(weather::WeatherAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-weather","action":"storm"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let init = handle(
        &mut app,
        Control::SimWeather(weather::WeatherAction::Status),
    );
    assert_eq!(init["ok"], true, "{init}");
    assert_eq!(init["weather"]["kind"], "clear");
    assert_eq!(init["weather"]["active"], false);

    let rain = handle(
        &mut app,
        Control::SimWeather(weather::WeatherAction::Set(WeatherKind::Rain)),
    );
    assert_eq!(rain["ok"], true, "{rain}");
    assert_eq!(rain["weather"]["kind"], "rain");
    assert_eq!(rain["weather"]["active"], true);

    let cleared = handle(
        &mut app,
        Control::SimWeather(weather::WeatherAction::Set(WeatherKind::Clear)),
    );
    assert_eq!(cleared["ok"], true, "{cleared}");
    assert_eq!(cleared["weather"]["kind"], "clear");
    assert_eq!(cleared["weather"]["active"], false);
}

#[test]
fn sim_env_control_contract_triggers_sunbath_scratch_stop_and_reports_milestones() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-env","action":"sunbath"}"#),
        Ok(Control::SimEnv(env_act::EnvAction::Sunbath))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-env","action":"scratch"}"#),
        Ok(Control::SimEnv(env_act::EnvAction::Scratch))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-env","action":"stop"}"#),
        Ok(Control::SimEnv(env_act::EnvAction::Stop))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-env","action":"status"}"#),
        Ok(Control::SimEnv(env_act::EnvAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-env","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let init = handle(&mut app, Control::SimEnv(env_act::EnvAction::Status));
    assert_eq!(init["ok"], true, "{init}");
    assert_eq!(init["env"]["kind"], "none");
    assert_eq!(init["env"]["sunbath_active"], false);

    let sun = handle(&mut app, Control::SimEnv(env_act::EnvAction::Sunbath));
    assert_eq!(sun["ok"], true, "{sun}");
    assert_eq!(sun["env"]["kind"], "sunbath");
    assert_eq!(sun["env"]["sunbath_active"], true);
    assert_eq!(sun["env"]["milestones"]["sunbath_sessions"], 1);

    let scratch = handle(&mut app, Control::SimEnv(env_act::EnvAction::Scratch));
    assert_eq!(scratch["ok"], true, "{scratch}");
    assert_eq!(scratch["env"]["kind"], "scratch");
    assert_eq!(scratch["env"]["scratch_active"], true);
    assert_eq!(scratch["env"]["milestones"]["scratch_sessions"], 1);

    let stopped = handle(&mut app, Control::SimEnv(env_act::EnvAction::Stop));
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert_eq!(stopped["env"]["kind"], "none");
    assert_eq!(stopped["env"]["scratch_active"], false);
}

#[test]
fn sim_nest_and_pawprints_control_contract() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-nest","action":"place","x":640}"#),
        Ok(Control::SimNest(nest_pawprints::NestAction::Place(Some(
            640
        ))))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-nest","action":"place"}"#),
        Ok(Control::SimNest(nest_pawprints::NestAction::Place(None)))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-nest","action":"nap"}"#),
        Ok(Control::SimNest(nest_pawprints::NestAction::Nap))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-nest","action":"remove"}"#),
        Ok(Control::SimNest(nest_pawprints::NestAction::Remove))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-nest","action":"status"}"#),
        Ok(Control::SimNest(nest_pawprints::NestAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-nest","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );
    assert!(matches!(
        parse(r#"{"cmd":"sim-pawprints"}"#),
        Ok(Control::SimPawprints)
    ));

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let init = handle(
        &mut app,
        Control::SimNest(nest_pawprints::NestAction::Status),
    );
    assert_eq!(init["ok"], true, "{init}");
    assert_eq!(init["nest"]["placed"], false);

    let placed = handle(
        &mut app,
        Control::SimNest(nest_pawprints::NestAction::Place(Some(500))),
    );
    assert_eq!(placed["ok"], true, "{placed}");
    assert_eq!(placed["nest"]["placed"], true);
    assert_eq!(placed["nest"]["anchor_x"], 500);

    let nap = handle(&mut app, Control::SimNest(nest_pawprints::NestAction::Nap));
    assert_eq!(nap["ok"], true, "{nap}");
    assert_eq!(nap["nest"]["placed"], true);

    let removed = handle(
        &mut app,
        Control::SimNest(nest_pawprints::NestAction::Remove),
    );
    assert_eq!(removed["ok"], true, "{removed}");
    assert_eq!(removed["nest"]["placed"], false);
    assert_eq!(removed["nest"]["occupied"], false);

    let paws = handle(&mut app, Control::SimPawprints);
    assert_eq!(paws["ok"], true, "{paws}");
    assert_eq!(paws["pawprints"]["active"], true);
    assert_eq!(paws["pawprints"]["trigger_count"], 1);
}

#[test]
fn sim_skit_control_contract_triggers_with_peer_and_reports_status() {
    use whisker_core::event::PeerSkitKind;

    assert!(matches!(
        parse(r#"{"cmd":"sim-skit","action":"blink"}"#),
        Ok(Control::SimSkit(peer_skit::SkitAction::Trigger(
            PeerSkitKind::SyncSlowBlink
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-skit","action":"yarn"}"#),
        Ok(Control::SimSkit(peer_skit::SkitAction::Trigger(
            PeerSkitKind::ShareYarn
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-skit","action":"nuzzle"}"#),
        Ok(Control::SimSkit(peer_skit::SkitAction::Trigger(
            PeerSkitKind::CheekNuzzle
        )))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-skit","action":"status"}"#),
        Ok(Control::SimSkit(peer_skit::SkitAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-skit","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let pos = app.world.pos;
    let ping = handle(
        &mut app,
        Control::PeerPing {
            id: "cat-2".into(),
            pos: Point::new(pos.x + 120, pos.y),
            head: Point::new(pos.x + 180, pos.y + 40),
            facing_left: true,
            secs: 30,
        },
    );
    assert_eq!(ping["ok"], true, "{ping}");

    let triggered = handle(
        &mut app,
        Control::SimSkit(peer_skit::SkitAction::Trigger(PeerSkitKind::CheekNuzzle)),
    );
    assert_eq!(triggered["ok"], true, "{triggered}");
    assert_eq!(triggered["skit"]["active"], true);
    assert_eq!(triggered["skit"]["kind"], "nuzzle");
    assert_eq!(triggered["skit"]["peer_id"], "cat-2");
}
