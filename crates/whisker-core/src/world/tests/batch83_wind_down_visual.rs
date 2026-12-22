//! Batch 83 午间小憩与晚安仪式视觉快照派生接口单测：验证 `Idle`/`Counting` 抑制、`Nap`/`Goodnight` `Resting` 参数与全门控即时归 `None`。

use super::*;

fn fresh_world(seed: u64) -> World {
    World::new(
        Point::new(100, 792),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1080),
        seed,
    )
}

fn assert_unit_finite(val: f32, label: &str) {
    assert!(val.is_finite(), "{label} 必须为有限值，实际={val}");
    assert!(
        (0.0..=1.0).contains(&val),
        "{label} 必须落在 [0.0, 1.0]，实际={val}"
    );
}

#[test]
fn wind_down_visual_returns_none_in_idle_and_counting() {
    let mut w = fresh_world(8301);
    assert!(w.wind_down_visual_snapshot().is_none());

    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(2_000), MonoMs(0));
    let _ = w.tick(MonoMs(500));
    assert!(matches!(
        w.wind_down_status(MonoMs(500)),
        WindDownStatus::Counting { .. }
    ));
    assert!(w.wind_down_visual_snapshot().is_none());

    let _ = w.cancel_wind_down();
    assert_eq!(w.wind_down_status(MonoMs(600)), WindDownStatus::Idle);
    assert!(w.wind_down_visual_snapshot().is_none());
}

#[test]
fn wind_down_visual_nap_resting_has_zero_night_lamp() {
    let mut w = fresh_world(8302);
    let _ = w.start_wind_down(WindDownKind::MiddayNap, Some(1_000), MonoMs(0));
    let _ = w.tick(MonoMs(1_500));

    let snap = w
        .wind_down_visual_snapshot()
        .expect("Nap Resting 态应导出视觉快照");
    assert_eq!(snap.mode, WindDownVisualMode::Nap);
    assert_eq!(snap.night_lamp_intensity, 0.0);
    assert_unit_finite(snap.phase, "nap.phase");
    assert_unit_finite(snap.intensity, "nap.intensity");
    assert!(snap.intensity > 0.0);
}

#[test]
fn wind_down_visual_goodnight_resting_breathes_with_night_lamp() {
    let mut w = fresh_world(8303);
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
    let _ = w.tick(MonoMs(1_200));

    let s1 = w
        .wind_down_visual_snapshot()
        .expect("Goodnight Resting 态应导出视觉快照");
    assert_eq!(s1.mode, WindDownVisualMode::Goodnight);
    assert!(s1.night_lamp_intensity > 0.0);
    assert_unit_finite(s1.phase, "goodnight.s1.phase");
    assert_unit_finite(s1.intensity, "goodnight.s1.intensity");
    assert_unit_finite(s1.night_lamp_intensity, "goodnight.s1.night_lamp_intensity");

    // 推进半个呼吸周期，相位与强度应平滑变化且始终有限有界。
    let _ = w.tick(MonoMs(1_200 + WIND_DOWN_VISUAL_BREATH_MS / 2));
    let s2 = w
        .wind_down_visual_snapshot()
        .expect("呼吸推进中应持续导出视觉快照");
    assert_eq!(s2.mode, WindDownVisualMode::Goodnight);
    assert!(s2.night_lamp_intensity > 0.0);
    assert_ne!(s2.phase, s1.phase);
    assert_unit_finite(s2.phase, "goodnight.s2.phase");
    assert_unit_finite(s2.intensity, "goodnight.s2.intensity");
    assert_unit_finite(s2.night_lamp_intensity, "goodnight.s2.night_lamp_intensity");
}

#[test]
fn wind_down_visual_suppresses_immediately_on_all_gates() {
    enum GateCase {
        PasswordFocus,
        DoNotDisturb,
        DragHeld,
        Departing,
    }

    let cases = [
        GateCase::PasswordFocus,
        GateCase::DoNotDisturb,
        GateCase::DragHeld,
        GateCase::Departing,
    ];

    for (idx, gate) in cases.into_iter().enumerate() {
        let mut w = fresh_world(8310 + idx as u64);
        let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
        let _ = w.tick(MonoMs(1_100));
        assert!(w.wind_down_visual_snapshot().is_some());

        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: true,
                    now: MonoMs(1_200),
                });
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(true);
            }
            GateCase::DragHeld => {
                let _ = w.handle(Event::DragStart {
                    pos: Point::new(150, 850),
                });
            }
            GateCase::Departing => {
                let _ = w.handle(Event::RequestQuit {
                    reason: "batch83_gate".into(),
                    now: MonoMs(1_200),
                });
                assert!(w.is_departing());
            }
        }

        // 即时抑制：无需等待下一拍，快照立刻返回 None。
        assert!(w.wind_down_visual_snapshot().is_none());
    }
}
