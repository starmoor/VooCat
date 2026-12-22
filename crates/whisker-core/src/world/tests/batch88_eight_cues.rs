//! Batch 88 八路陪伴信号全量联合回归：覆盖 `wind_down`、`wind_down_visual`、`idle_theater`、`ritual_cue`、`celebration_cue`、`mood_spark_cue`、`rest_cue` 与 `morning_cue` 并行激活、按序收尾、全门控清扫与极端节拍稳定性。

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
fn eight_signals_coexist_and_finish_in_strict_order() {
    let mut w = fresh_world(8801);
    let mut celeb = CelebrationCueState::new();
    let mut spark = MoodSparkCueState::new();
    let mut rest = RestCueState::new();
    let mut morning = MorningCueState::new();

    // 开启晚安仪式并推进至 Resting，自动激活 wind_down_visual 与 SleepBubble。
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
    let _ = w.tick(MonoMs(1_100));
    assert!(matches!(
        w.wind_down_status(MonoMs(1_100)),
        WindDownStatus::Resting {
            kind: WindDownKind::Goodnight
        }
    ));
    assert_eq!(
        w.wind_down_visual_snapshot().map(|s| s.mode),
        Some(WindDownVisualMode::Goodnight)
    );
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::SleepBubble)
    );

    // 同步触发 BathShake、rest_cue、morning_cue、celebration_cue 与 mood_spark_cue。
    assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
    assert!(w.trigger_rest_cue(&mut rest, RestCueKind::WaterCup));
    assert!(w.trigger_morning_cue(&mut morning, MorningCueKind::MorningSun));
    assert!(w.trigger_celebration_cue(&mut celeb, 0x8801));
    assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Greeting));

    // t = +600ms：八路信号全部活跃且互不抢占。
    let mut now = 1_700u64;
    let step = 600u64;
    w.tick_idle_theater(MonoMs(now), step);
    w.tick_ritual_cue(MonoMs(now), step);
    w.tick_rest_cue(&mut rest, step);
    w.tick_morning_cue(&mut morning, step);
    w.tick_celebration_cue(&mut celeb, step);
    w.tick_mood_spark_cue(&mut spark, step);
    assert!(w.wind_down_visual_snapshot().is_some());
    assert!(w.idle_theater_snapshot().is_some());
    assert!(w.ritual_cue_snapshot().is_some());
    assert!(w.rest_cue_snapshot(&rest).is_some());
    assert!(w.morning_cue_snapshot(&morning).is_some());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());
    assert!(w.mood_spark_cue_snapshot(&spark).is_some());

    // t = +1_400ms：mood_spark_cue 第一个回落 None。
    now += 800;
    w.tick_idle_theater(MonoMs(now), 800);
    w.tick_ritual_cue(MonoMs(now), 800);
    w.tick_rest_cue(&mut rest, 800);
    w.tick_morning_cue(&mut morning, 800);
    w.tick_celebration_cue(&mut celeb, 800);
    w.tick_mood_spark_cue(&mut spark, 800);
    assert!(w.mood_spark_cue_snapshot(&spark).is_none());
    assert!(w.ritual_cue_snapshot().is_some());
    assert!(w.rest_cue_snapshot(&rest).is_some());
    assert!(w.morning_cue_snapshot(&morning).is_some());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());

    // t = +1_800ms：BathShake 第二个回落 None。
    now += 400;
    w.tick_idle_theater(MonoMs(now), 400);
    w.tick_ritual_cue(MonoMs(now), 400);
    w.tick_rest_cue(&mut rest, 400);
    w.tick_morning_cue(&mut morning, 400);
    w.tick_celebration_cue(&mut celeb, 400);
    w.tick_mood_spark_cue(&mut spark, 400);
    assert!(w.ritual_cue_snapshot().is_none());
    assert!(w.rest_cue_snapshot(&rest).is_some());
    assert!(w.morning_cue_snapshot(&morning).is_some());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());

    // t = +2_600ms：rest_cue 第三个回落 None。
    now += 800;
    w.tick_idle_theater(MonoMs(now), 800);
    w.tick_ritual_cue(MonoMs(now), 800);
    w.tick_rest_cue(&mut rest, 800);
    w.tick_morning_cue(&mut morning, 800);
    w.tick_celebration_cue(&mut celeb, 800);
    w.tick_mood_spark_cue(&mut spark, 800);
    assert!(w.rest_cue_snapshot(&rest).is_none());
    assert!(w.morning_cue_snapshot(&morning).is_some());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());

    // t = +3_000ms：morning_cue 第四个回落 None。
    now += 400;
    w.tick_idle_theater(MonoMs(now), 400);
    w.tick_ritual_cue(MonoMs(now), 400);
    w.tick_rest_cue(&mut rest, 400);
    w.tick_morning_cue(&mut morning, 400);
    w.tick_celebration_cue(&mut celeb, 400);
    w.tick_mood_spark_cue(&mut spark, 400);
    assert!(w.morning_cue_snapshot(&morning).is_none());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());

    // t = +3_200ms：celebration_cue 第五个回落 None，长驻三路保持稳定。
    now += 200;
    w.tick_idle_theater(MonoMs(now), 200);
    w.tick_ritual_cue(MonoMs(now), 200);
    w.tick_rest_cue(&mut rest, 200);
    w.tick_morning_cue(&mut morning, 200);
    w.tick_celebration_cue(&mut celeb, 200);
    w.tick_mood_spark_cue(&mut spark, 200);
    assert!(w.celebration_cue_snapshot(&celeb).is_none());
    assert!(matches!(
        w.wind_down_status(MonoMs(now)),
        WindDownStatus::Resting {
            kind: WindDownKind::Goodnight
        }
    ));
    assert!(w.wind_down_visual_snapshot().is_some());
    assert!(w.idle_theater_snapshot().is_some());

    // 主动取消收尾后，长驻三路同步干净回收。
    let _ = w.cancel_wind_down();
    let _ = w.tick(MonoMs(now + 100));
    assert_eq!(w.wind_down_status(MonoMs(now + 100)), WindDownStatus::Idle);
    assert!(w.wind_down_visual_snapshot().is_none());
    assert!(w.idle_theater_snapshot().is_none());
}

#[test]
fn all_gates_sweep_eight_signals_immediately_without_resurrection() {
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
        let mut w = fresh_world(8810 + idx as u64);
        let mut celeb = CelebrationCueState::new();
        let mut spark = MoodSparkCueState::new();
        let mut rest = RestCueState::new();
        let mut morning = MorningCueState::new();

        // 八路信号并行激活。
        let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
        let _ = w.tick(MonoMs(1_100));
        assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
        assert!(w.trigger_rest_cue(&mut rest, RestCueKind::StretchArc));
        assert!(w.trigger_morning_cue(&mut morning, MorningCueKind::DewDrop));
        assert!(w.trigger_celebration_cue(&mut celeb, 880 + idx as u32));
        assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Playful));
        w.tick_rest_cue(&mut rest, 300);
        w.tick_morning_cue(&mut morning, 300);
        w.tick_celebration_cue(&mut celeb, 400);
        w.tick_mood_spark_cue(&mut spark, 200);

        assert!(w.wind_down_visual_snapshot().is_some());
        assert!(w.idle_theater_snapshot().is_some());
        assert!(w.ritual_cue_snapshot().is_some());
        assert!(w.rest_cue_snapshot(&rest).is_some());
        assert!(w.morning_cue_snapshot(&morning).is_some());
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
                    reason: "batch88_gate".into(),
                    now: MonoMs(1_500),
                });
                assert!(w.is_departing());
            }
        }

        // 即时抑制：无需等待下一拍，全部快照立刻返回 None。
        assert!(w.wind_down_visual_snapshot().is_none());
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.rest_cue_snapshot(&rest).is_none());
        assert!(w.morning_cue_snapshot(&morning).is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(w.mood_spark_cue_snapshot(&spark).is_none());

        // 推进一拍清扫内部活动态。
        let _ = w.tick(MonoMs(1_600));
        w.tick_rest_cue(&mut rest, 100);
        w.tick_morning_cue(&mut morning, 100);
        w.tick_celebration_cue(&mut celeb, 100);
        w.tick_mood_spark_cue(&mut spark, 100);
        assert!(w.wind_down_visual_snapshot().is_none());
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.rest_cue_snapshot(&rest).is_none());
        assert!(w.morning_cue_snapshot(&morning).is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(w.mood_spark_cue_snapshot(&spark).is_none());

        // 恢复门控后不复活旧动画。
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
                assert!(w.rest_cue_snapshot(&rest).is_none());
                assert!(w.morning_cue_snapshot(&morning).is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
                assert!(w.mood_spark_cue_snapshot(&spark).is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
                assert!(w.rest_cue_snapshot(&rest).is_none());
                assert!(w.morning_cue_snapshot(&morning).is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
                assert!(w.mood_spark_cue_snapshot(&spark).is_none());
            }
            GateCase::DragHeld => {
                assert_eq!(w.wind_down_status(MonoMs(1_600)), WindDownStatus::Idle);
                assert!(rest.snapshot().is_none());
                assert!(morning.snapshot().is_none());
                assert!(celeb.snapshot().is_none());
                assert!(spark.snapshot().is_none());
            }
            GateCase::Departing => {
                assert!(rest.snapshot().is_none());
                assert!(morning.snapshot().is_none());
                assert!(celeb.snapshot().is_none());
                assert!(spark.snapshot().is_none());
            }
        }
    }
}

#[test]
fn extreme_dt_sequence_keeps_all_eight_signals_finite_and_bounded() {
    let mut w = fresh_world(8820);
    let mut celeb = CelebrationCueState::new();
    let mut spark = MoodSparkCueState::new();
    let mut rest = RestCueState::new();
    let mut morning = MorningCueState::new();

    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
    let mut now = 1_100u64;
    let _ = w.tick(MonoMs(now));

    let dts = [
        0u64,
        1,
        16,
        33,
        300,
        1_400,
        2_600,
        3_000,
        3_200,
        60_000,
        u64::MAX / 8,
    ];

    for round in 0..44u64 {
        let dt = dts[round as usize % dts.len()];
        now = now.saturating_add(dt);

        if round % 2 == 0 {
            let kind = MorningCueKind::ALL[(round / 2) as usize % MorningCueKind::ALL.len()];
            let _ = w.trigger_morning_cue(&mut morning, kind);
        }
        if round % 3 == 0 {
            let kind = RestCueKind::ALL[(round / 3) as usize % RestCueKind::ALL.len()];
            let _ = w.trigger_rest_cue(&mut rest, kind);
        }
        if round % 4 == 0 {
            let kind = MoodSparkCueKind::ALL[(round / 4) as usize % MoodSparkCueKind::ALL.len()];
            let _ = w.trigger_mood_spark_cue(&mut spark, kind);
        }
        if round % 5 == 0 {
            let _ = w.trigger_celebration_cue(&mut celeb, 4_000 + round as u32);
        }
        if round % 6 == 0 {
            let _ = w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(now));
        }

        let _ = w.tick(MonoMs(now));
        w.tick_rest_cue(&mut rest, dt);
        w.tick_morning_cue(&mut morning, dt);
        w.tick_celebration_cue(&mut celeb, dt);
        w.tick_mood_spark_cue(&mut spark, dt);

        if let Some(s) = w.wind_down_visual_snapshot() {
            assert_unit_finite(s.phase, "wind_down_visual.phase");
            assert_unit_finite(s.intensity, "wind_down_visual.intensity");
            assert_unit_finite(
                s.night_lamp_intensity,
                "wind_down_visual.night_lamp_intensity",
            );
        }
        if let Some(s) = w.idle_theater_snapshot() {
            assert_unit_finite(s.phase, "idle_theater.phase");
            assert_unit_finite(s.intensity, "idle_theater.intensity");
        }
        if let Some(s) = w.ritual_cue_snapshot() {
            assert_unit_finite(s.phase, "ritual_cue.phase");
            assert_unit_finite(s.intensity, "ritual_cue.intensity");
        }
        if let Some(s) = w.rest_cue_snapshot(&rest) {
            assert_unit_finite(s.phase, "rest_cue.phase");
            assert_unit_finite(s.intensity, "rest_cue.intensity");
        }
        if let Some(s) = w.morning_cue_snapshot(&morning) {
            assert_unit_finite(s.phase, "morning_cue.phase");
            assert_unit_finite(s.intensity, "morning_cue.intensity");
        }
        if let Some(s) = w.celebration_cue_snapshot(&celeb) {
            assert_unit_finite(s.phase, "celebration_cue.phase");
            assert_unit_finite(s.intensity, "celebration_cue.intensity");
        }
        if let Some(s) = w.mood_spark_cue_snapshot(&spark) {
            assert_unit_finite(s.phase, "mood_spark_cue.phase");
            assert_unit_finite(s.intensity, "mood_spark_cue.intensity");
        }
    }
}
