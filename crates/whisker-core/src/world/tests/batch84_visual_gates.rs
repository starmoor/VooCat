//! Batch 84 `wind_down_visual` 与五大陪伴信号全量联合回归：验证 `Nap`→取消→`Goodnight` 模式切换一致性、全门控同步清扫与极端节拍呼吸有界性。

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
fn nap_cancel_goodnight_switch_stays_consistent_without_polluting_other_cues() {
    let mut w = fresh_world(8401);
    let mut celeb = CelebrationCueState::new();
    let mut spark = MoodSparkCueState::new();

    // 同步激活轻庆祝与微光，作为不受 wind_down 切换影响的对照信号。
    assert!(w.trigger_celebration_cue(&mut celeb, 0x8401));
    assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Greeting));

    // 1. 启动 Nap 并推进至 Resting。
    let _ = w.start_wind_down(WindDownKind::MiddayNap, Some(1_000), MonoMs(0));
    let _ = w.tick(MonoMs(500));
    assert!(w.wind_down_visual_snapshot().is_none());

    let _ = w.tick(MonoMs(1_100));
    let nap = w
        .wind_down_visual_snapshot()
        .expect("Nap Resting 应导出视觉快照");
    assert_eq!(nap.mode, WindDownVisualMode::Nap);
    assert_eq!(nap.night_lamp_intensity, 0.0);
    assert_unit_finite(nap.phase, "nap.phase");
    assert_unit_finite(nap.intensity, "nap.intensity");
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::SleepBubble)
    );
    assert!(w.celebration_cue_snapshot(&celeb).is_some());
    assert!(w.mood_spark_cue_snapshot(&spark).is_some());

    // 2. 取消 Nap 后 wind_down_visual 与 SleepBubble 即时回收，其余信号不受污染。
    let _ = w.cancel_wind_down();
    assert!(w.wind_down_visual_snapshot().is_none());
    let _ = w.tick(MonoMs(1_200));
    assert_eq!(w.wind_down_status(MonoMs(1_200)), WindDownStatus::Idle);
    assert!(w.wind_down_visual_snapshot().is_none());
    assert!(w.idle_theater_snapshot().is_none());
    assert_eq!(
        w.celebration_cue_snapshot(&celeb).map(|s| s.seed),
        Some(0x8401)
    );
    assert_eq!(
        w.mood_spark_cue_snapshot(&spark).map(|s| s.kind),
        Some(MoodSparkCueKind::Greeting)
    );

    // 3. 切入 Goodnight 并推进至 Resting，夜灯强度 > 0.0。
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(1_200));
    let _ = w.tick(MonoMs(2_300));
    let gn = w
        .wind_down_visual_snapshot()
        .expect("Goodnight Resting 应导出视觉快照");
    assert_eq!(gn.mode, WindDownVisualMode::Goodnight);
    assert!(gn.night_lamp_intensity > 0.0);
    assert_unit_finite(gn.phase, "goodnight.phase");
    assert_unit_finite(gn.intensity, "goodnight.intensity");
    assert_unit_finite(gn.night_lamp_intensity, "goodnight.night_lamp_intensity");
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::SleepBubble)
    );
    // 对照信号仍保持活跃且未受污染。
    assert_eq!(
        w.celebration_cue_snapshot(&celeb).map(|s| s.seed),
        Some(0x8401)
    );
    assert_eq!(
        w.mood_spark_cue_snapshot(&spark).map(|s| s.kind),
        Some(MoodSparkCueKind::Greeting)
    );

    // 4. 取消 Goodnight 后立即归 None。
    let _ = w.cancel_wind_down();
    assert!(w.wind_down_visual_snapshot().is_none());
}

#[test]
fn all_gates_sweep_wind_down_visual_and_five_signals_together() {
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
        let mut w = fresh_world(8410 + idx as u64);
        let mut celeb = CelebrationCueState::new();
        let mut spark = MoodSparkCueState::new();

        // Goodnight(Resting) 并行激活全部信号。
        let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
        let _ = w.tick(MonoMs(1_100));
        assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
        assert!(w.trigger_celebration_cue(&mut celeb, 840 + idx as u32));
        assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Affection));
        w.tick_celebration_cue(&mut celeb, 400);
        w.tick_mood_spark_cue(&mut spark, 200);

        assert!(w.wind_down_visual_snapshot().is_some());
        assert!(w.idle_theater_snapshot().is_some());
        assert!(w.ritual_cue_snapshot().is_some());
        assert!(w.celebration_cue_snapshot(&celeb).is_some());
        assert!(w.mood_spark_cue_snapshot(&spark).is_some());

        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: true,
                    now: MonoMs(1_500),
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
                    reason: "batch84_gate".into(),
                    now: MonoMs(1_500),
                });
                assert!(w.is_departing());
            }
        }

        // 即时抑制：无需等待下一拍，全部快照同步归 None。
        assert!(w.wind_down_visual_snapshot().is_none());
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(w.mood_spark_cue_snapshot(&spark).is_none());

        // 推进一拍清扫内部活动态。
        let _ = w.tick(MonoMs(1_600));
        w.tick_celebration_cue(&mut celeb, 100);
        w.tick_mood_spark_cue(&mut spark, 100);
        assert!(w.wind_down_visual_snapshot().is_none());
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(w.mood_spark_cue_snapshot(&spark).is_none());

        // 恢复门控后不复活旧动画（DND 下 wind_down_visual 随 Resting 恢复，但其余已清空动画不复活）。
        match gate {
            GateCase::PasswordFocus => {
                assert_eq!(w.wind_down_status(MonoMs(1_600)), WindDownStatus::Idle);
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_700),
                });
                assert!(w.wind_down_visual_snapshot().is_none());
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
                assert!(w.mood_spark_cue_snapshot(&spark).is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
                assert!(w.mood_spark_cue_snapshot(&spark).is_none());
            }
            GateCase::DragHeld => {
                assert_eq!(w.wind_down_status(MonoMs(1_600)), WindDownStatus::Idle);
                assert!(celeb.snapshot().is_none());
                assert!(spark.snapshot().is_none());
            }
            GateCase::Departing => {
                assert!(celeb.snapshot().is_none());
                assert!(spark.snapshot().is_none());
            }
        }
    }
}

#[test]
fn extreme_dt_breathing_keeps_wind_down_visual_finite_and_bounded() {
    let mut w = fresh_world(8420);
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
    let mut now = 1_100u64;
    let _ = w.tick(MonoMs(now));

    let dts = [0u64, 1, 16, 260, 2_600, 5_200, 60_000, u64::MAX / 8];

    for round in 0..32u64 {
        let dt = dts[round as usize % dts.len()];
        now = now.saturating_add(dt);
        let _ = w.tick(MonoMs(now));
        let snap = w
            .wind_down_visual_snapshot()
            .expect("Goodnight Resting 极端节拍下应保持稳定可导出");
        assert_eq!(snap.mode, WindDownVisualMode::Goodnight);
        assert_unit_finite(snap.phase, "extreme.phase");
        assert_unit_finite(snap.intensity, "extreme.intensity");
        assert_unit_finite(snap.night_lamp_intensity, "extreme.night_lamp_intensity");
        assert!(snap.night_lamp_intensity > 0.0);
    }
}
