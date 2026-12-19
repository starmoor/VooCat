//! 快捷喝水歇眼倒计时（`sim-timer`）与每日猫步计步器（`sim-pedometer`）双向控制协议契约测试。

use super::*;
use crate::runtime::control::timer_pedometer::TimerAction;

#[test]
fn sim_timer_and_pedometer_control_contract() {
    assert!(matches!(
        parse(r#"{"cmd":"sim-timer","action":"start","minutes":15,"label":"起身喝水"}"#),
        Ok(Control::SimTimer(TimerAction::Start {
            minutes: 15,
            ref label
        })) if label == "起身喝水"
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-timer","action":"start","minutes":5}"#),
        Ok(Control::SimTimer(TimerAction::Start {
            minutes: 5,
            ref label
        })) if label.is_empty()
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-timer","action":"cancel"}"#),
        Ok(Control::SimTimer(TimerAction::Cancel))
    ));
    assert!(matches!(
        parse(r#"{"cmd":"sim-timer","action":"status"}"#),
        Ok(Control::SimTimer(TimerAction::Status))
    ));
    assert!(
        parse(r#"{"cmd":"sim-timer","action":"start","minutes":0}"#)
            .unwrap_err()
            .contains("1..=180")
    );
    assert!(
        parse(r#"{"cmd":"sim-timer","action":"start","minutes":999}"#)
            .unwrap_err()
            .contains("1..=180")
    );
    assert!(
        parse(r#"{"cmd":"sim-timer","action":"bogus"}"#)
            .unwrap_err()
            .contains("不认识")
    );
    assert!(matches!(
        parse(r#"{"cmd":"sim-pedometer"}"#),
        Ok(Control::SimPedometer)
    ));

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let init = handle(&mut app, Control::SimTimer(TimerAction::Status));
    assert_eq!(init["ok"], true, "{init}");
    assert_eq!(init["timer"]["active"], false);
    assert_eq!(init["timer"]["completed_count"], 0);

    let started = handle(
        &mut app,
        Control::SimTimer(TimerAction::Start {
            minutes: 10,
            label: String::new(),
        }),
    );
    assert_eq!(started["ok"], true, "{started}");
    assert_eq!(started["timer"]["active"], true);
    assert_eq!(started["timer"]["total_ms"], 600_000);
    assert_eq!(
        started["timer"]["label"],
        whisker_core::world::QUICK_TIMER_DEFAULT_LABEL
    );

    let canceled = handle(&mut app, Control::SimTimer(TimerAction::Cancel));
    assert_eq!(canceled["ok"], true, "{canceled}");
    assert_eq!(canceled["timer"]["active"], false);

    let pedo = handle(&mut app, Control::SimPedometer);
    assert_eq!(pedo["ok"], true, "{pedo}");
    assert_eq!(pedo["pedometer"]["steps_today"], 0);
    assert_eq!(pedo["pedometer"]["window_jumps_today"], 0);
    assert_eq!(pedo["pedometer"]["distance_px_today"], 0);
}
