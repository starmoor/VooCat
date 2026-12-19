//! `sim-drink` 与 `sim-todo-clear` 控制协议解析与分发契约单元测试。

use super::*;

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
    assert!(nx >= wx && nx <= wx + ww, "nest_anchor_x 越界: {reply}");
    assert!(bx >= wx && bx <= wx + ww, "water_bowl_x 越界: {reply}");
    assert_ne!(nx, bx, "猫窝与小水碗不应重叠: {reply}");
}
