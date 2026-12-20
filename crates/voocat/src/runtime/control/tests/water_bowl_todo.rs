//! `sim-drink`、`sim-todo-clear`、`sim-breathe` 与 `sim-plant` 控制协议解析与分发契约单元测试。

use super::*;
use crate::runtime::control::water_bowl_todo::PlantAction;

#[test]
fn sim_drink_and_todo_clear_contract_round_trips() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-drink"}"#),
        Ok(Control::SimDrink)
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-todo-clear"}"#),
        Ok(Control::SimTodoClear)
    ));

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let drink = handle(&mut app, Control::SimDrink);
    assert_eq!(drink["ok"], true, "{drink}");
    assert_eq!(drink["water_bowl"]["active"], true);
    assert_eq!(drink["water_bowl"]["phase"], "approaching");
    assert_eq!(drink["water_bowl"]["drinks_today"], 1);
    assert_eq!(drink["water_bowl"]["drink_checkins"], 1);

    let todo = handle(&mut app, Control::SimTodoClear);
    assert_eq!(todo["ok"], true, "{todo}");
    assert_eq!(todo["milestones"]["todo_clears"], 1);
    assert_eq!(todo["milestones"]["drink_checkins"], 1);
    assert_eq!(todo["pawprints_active"], true);
}

#[test]
fn sim_reset_props_round_trips_and_returns_clamped_anchors() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-reset-props"}"#),
        Ok(Control::SimResetProps)
    ));

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let _ = handle(
        &mut app,
        Control::SimNest(nest_pawprints::NestAction::Place(Some(99_999))),
    );
    let reply = handle(&mut app, Control::SimResetProps);
    assert_eq!(reply["ok"], true, "{reply}");
    let anchors = &reply["anchors"];
    let wa = &anchors["work_area"];
    let wx = wa["x"].as_i64().unwrap_or(0);
    let ww = wa["w"].as_i64().unwrap_or(0);
    let nx = anchors["nest_anchor_x"].as_i64().unwrap_or(-1);
    let bx = anchors["water_bowl_x"].as_i64().unwrap_or(-1);
    let px = anchors["plant_x"].as_i64().unwrap_or(-1);
    assert!(nx >= wx && nx <= wx + ww, "nest_anchor_x 越界: {reply}");
    assert!(bx >= wx && bx <= wx + ww, "water_bowl_x 越界: {reply}");
    assert!(px >= wx && px <= wx + ww, "plant_x 越界: {reply}");
    assert_ne!(nx, bx, "猫窝与小水碗不应重叠: {reply}");
    assert_ne!(px, nx, "小花盆与猫窝不应重叠: {reply}");
    assert_ne!(px, bx, "小花盆与小水碗不应重叠: {reply}");
}

#[test]
fn sim_breathe_parses_and_drives_world_breathing_guide() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-breathe"}"#),
        Ok(Control::SimBreathe { enable: None })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-breathe","enable":true}"#),
        Ok(Control::SimBreathe { enable: Some(true) })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-breathe","enable":false}"#),
        Ok(Control::SimBreathe {
            enable: Some(false)
        })
    ));
    assert!(
        parse(r#"{"cmd":"sim-breathe","enable":"yes"}"#)
            .unwrap_err()
            .contains("布尔值")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let on = handle(&mut app, Control::SimBreathe { enable: Some(true) });
    assert_eq!(on["ok"], true, "{on}");
    assert_eq!(on["breathing"]["active"], true);
    assert_eq!(on["breathing"]["phase"], "inhale");
    assert_eq!(on["breathing"]["cycle"], 1);
    assert_eq!(on["breathing"]["total_cycles"], 4);
    assert_eq!(on["breathing"]["remaining_secs"], 64);

    // 默认切换（None）关闭
    let toggle_off = handle(&mut app, Control::SimBreathe { enable: None });
    assert_eq!(toggle_off["ok"], true, "{toggle_off}");
    assert_eq!(toggle_off["breathing"]["active"], false);
    assert_eq!(toggle_off["breathing"]["remaining_secs"], 0);

    // 再次默认切换（None）重新开启
    let toggle_on = handle(&mut app, Control::SimBreathe { enable: None });
    assert_eq!(toggle_on["ok"], true, "{toggle_on}");
    assert_eq!(toggle_on["breathing"]["active"], true);

    // 显式关闭
    let off = handle(
        &mut app,
        Control::SimBreathe {
            enable: Some(false),
        },
    );
    assert_eq!(off["ok"], true, "{off}");
    assert_eq!(off["breathing"]["active"], false);
}

#[test]
fn sim_plant_parses_and_drives_world_desk_plant() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-plant"}"#),
        Ok(Control::SimPlant(PlantAction::Toggle))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-plant","action":"on"}"#),
        Ok(Control::SimPlant(PlantAction::On))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-plant","action":"off"}"#),
        Ok(Control::SimPlant(PlantAction::Off))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-plant","action":"water"}"#),
        Ok(Control::SimPlant(PlantAction::Water))
    ));
    assert!(
        parse(r#"{"cmd":"sim-plant","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let on = handle(&mut app, Control::SimPlant(PlantAction::On));
    assert_eq!(on["ok"], true, "{on}");
    assert_eq!(on["plant"]["active"], true);
    assert_eq!(on["plant"]["stage"], "seedling");
    assert_eq!(on["plant"]["waterings"], 0);

    let water = handle(&mut app, Control::SimPlant(PlantAction::Water));
    assert_eq!(water["ok"], true, "{water}");
    assert_eq!(water["plant"]["active"], true);
    assert_eq!(water["plant"]["stage"], "sprout");
    assert_eq!(water["plant"]["waterings"], 1);
    assert!(water["plant"]["watered_pulse"].as_f64().unwrap_or(0.0) > 0.5);

    let off = handle(&mut app, Control::SimPlant(PlantAction::Off));
    assert_eq!(off["ok"], true, "{off}");
    assert_eq!(off["plant"]["active"], false);
    assert_eq!(off["plant"]["waterings"], 1);

    // CLI 互斥选项校验
    let err1 =
        crate::cli::dispatch(&["sim-plant".into(), "--on".into(), "--off".into()]).unwrap_err();
    assert!(err1.contains("--on") && err1.contains("--off"), "{err1}");
    let err2 =
        crate::cli::dispatch(&["sim-plant".into(), "--off".into(), "--water".into()]).unwrap_err();
    assert!(err2.contains("--off") && err2.contains("--water"), "{err2}");
}

#[test]
fn sim_milestone_parses_queries_and_previews_all_tiers() {
    use whisker_core::world::MilestoneEggTier;

    assert!(matches!(
        parse(r#"{"cmd":"sim-milestone"}"#),
        Ok(Control::SimMilestone { tier: None })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-milestone","tier":"focus"}"#),
        Ok(Control::SimMilestone {
            tier: Some(MilestoneEggTier::FocusChampion)
        })
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-milestone","tier":"plant"}"#),
        Ok(Control::SimMilestone {
            tier: Some(MilestoneEggTier::GreenThumb)
        })
    ));
    assert!(
        parse(r#"{"cmd":"sim-milestone","tier":"unknown"}"#)
            .unwrap_err()
            .contains("不认识")
    );
    assert!(
        parse(r#"{"cmd":"sim-milestone","tier":123}"#)
            .unwrap_err()
            .contains("字符串")
    );

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let empty = handle(&mut app, Control::SimMilestone { tier: None });
    assert_eq!(empty["ok"], true, "{empty}");
    assert_eq!(empty["milestone_egg"]["unlocked_count"], 0);
    assert_eq!(empty["milestone_egg"]["total_tiers"], 5);
    assert_eq!(
        empty["milestone_egg"]["last_unlocked"],
        serde_json::Value::Null
    );

    let focus = handle(
        &mut app,
        Control::SimMilestone {
            tier: Some(MilestoneEggTier::FocusChampion),
        },
    );
    assert_eq!(focus["ok"], true, "{focus}");
    assert_eq!(focus["milestone_egg"]["unlocked_count"], 1);
    assert_eq!(focus["milestone_egg"]["last_unlocked"], "focus");
    assert_eq!(focus["milestone_egg"]["last_micro_action"], "slow_blink");
    assert!(
        focus["milestone_egg"]["last_catchphrase"]
            .as_str()
            .unwrap_or("")
            .contains("专注达人")
    );

    let plant = handle(
        &mut app,
        Control::SimMilestone {
            tier: Some(MilestoneEggTier::GreenThumb),
        },
    );
    assert_eq!(plant["ok"], true, "{plant}");
    assert_eq!(plant["milestone_egg"]["unlocked_count"], 2);
    assert_eq!(plant["milestone_egg"]["last_unlocked"], "plant");
    assert_eq!(plant["milestone_egg"]["last_micro_action"], "ear_wiggle");

    // 非法 --tier 在 CLI 层即报错
    let err = crate::cli::dispatch(&["sim-milestone".into(), "--tier".into(), "invalid".into()])
        .unwrap_err();
    assert!(err.contains("--tier"), "{err}");
}

#[test]
fn sim_engagement_parses_and_returns_snapshot_and_stationary_lock() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-engagement"}"#),
        Ok(Control::SimEngagement)
    ));

    // CLI 非法选项在分发层即报错，确认命令已注册到 CLI
    let err = crate::cli::dispatch(&["sim-engagement".into(), "--unknown".into()]).unwrap_err();
    assert!(err.contains("unknown") || err.contains("选项"), "{err}");

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let idle = handle(&mut app, Control::SimEngagement);
    assert_eq!(idle["ok"], true, "{idle}");
    assert_eq!(idle["has_stationary_activity_lock"], false);
    assert_eq!(idle["engagement"]["stationary_lock"], false);
    assert_eq!(idle["engagement"]["hand_play_reaction"], "none");
    for key in [
        "engagement_willingness",
        "playfulness",
        "mood_score",
        "lively_norm",
        "curious_norm",
        "affectionate_norm",
    ] {
        let v = idle["engagement"][key].as_f64().expect("应为数值");
        assert!((0.0..=1.0).contains(&v), "{key} 越界: {v}");
    }

    // 开启呼吸引导后原地演出位移锁同步变为 true
    let _ = handle(&mut app, Control::SimBreathe { enable: Some(true) });
    let locked = handle(&mut app, Control::SimEngagement);
    assert_eq!(locked["ok"], true, "{locked}");
    assert_eq!(locked["has_stationary_activity_lock"], true);
    assert_eq!(locked["engagement"]["stationary_lock"], true);
}
