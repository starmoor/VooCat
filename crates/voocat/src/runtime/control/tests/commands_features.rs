//! 零食投喂、毛线球、微天气、环境互动、猫窝、肉垫印与多猫小剧场控制命令契约单元测试。

use super::*;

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
