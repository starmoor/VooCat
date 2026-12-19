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
