//! Batch 82 五大陪伴信号子系统联合回归：覆盖 `wind_down`、`idle_theater`、`ritual_cue`、`celebration_cue` 与 `mood_spark_cue` 并行激活、全门控清扫、极端节拍稳定性与重复触发幂等性。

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
fn five_subsystems_coexist_and_finish_in_order() {
    let mut w = fresh_world(8201);
    let mut celeb = CelebrationCueState::new();
    let mut spark = MoodSparkCueState::new();

    // 开启晚安仪式并推进至 Resting，自动激活 SleepBubble。
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(0));
    let _ = w.tick(MonoMs(1_100));
    assert!(matches!(
        w.wind_down_status(MonoMs(1_100)),
        WindDownStatus::Resting {
            kind: WindDownKind::Goodnight
        }
    ));
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::SleepBubble)
    );

    // 同步触发 BathShake、轻庆祝彩屑与伴随微光。
    assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
    assert!(w.trigger_celebration_cue(&mut celeb, 0xBEEF_8201));
    assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Greeting));

    // 推进 600ms：五者均保持活跃推进。
    w.tick_idle_theater(MonoMs(1_700), 600);
    w.tick_ritual_cue(MonoMs(1_700), 600);
    w.tick_celebration_cue(&mut celeb, 600);
    w.tick_mood_spark_cue(&mut spark, 600);

    let idle_mid = w.idle_theater_snapshot().expect("SleepBubble 应保持活跃");
    let ritual_mid = w.ritual_cue_snapshot().expect("BathShake 应保持活跃");
    let celeb_mid = w.celebration_cue_snapshot(&celeb).expect("彩屑应保持活跃");
    let spark_mid = w.mood_spark_cue_snapshot(&spark).expect("微光应保持活跃");
    assert_eq!(idle_mid.kind, WorldIdleTheaterKind::SleepBubble);
    assert_eq!(ritual_mid.kind, RitualCueKind::BathShake);
    assert_eq!(celeb_mid.seed, 0xBEEF_8201);
    assert_eq!(spark_mid.kind, MoodSparkCueKind::Greeting);
    assert_unit_finite(idle_mid.phase, "idle_mid.phase");
    assert_unit_finite(ritual_mid.phase, "ritual_mid.phase");
    assert_unit_finite(celeb_mid.phase, "celeb_mid.phase");
    assert_unit_finite(spark_mid.phase, "spark_mid.phase");

    // 推进至 1_400ms：mood_spark_cue 先干净回落 None，其余四者保持活跃。
    w.tick_idle_theater(MonoMs(2_500), 800);
    w.tick_ritual_cue(MonoMs(2_500), 800);
    w.tick_celebration_cue(&mut celeb, 800);
    w.tick_mood_spark_cue(&mut spark, 800);
    assert!(w.mood_spark_cue_snapshot(&spark).is_none());
    assert!(w.ritual_cue_snapshot().is_some());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());
    assert!(w.idle_theater_snapshot().is_some());

    // 再推进 600ms（累计 2_000ms）：BathShake 结束，彩屑与 SleepBubble 仍活跃。
    w.tick_idle_theater(MonoMs(3_100), 600);
    w.tick_ritual_cue(MonoMs(3_100), 600);
    w.tick_celebration_cue(&mut celeb, 600);
    w.tick_mood_spark_cue(&mut spark, 600);
    assert!(w.ritual_cue_snapshot().is_none());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());
    assert!(w.idle_theater_snapshot().is_some());

    // 再推进 1_200ms（累计 3_200ms）：celebration_cue 回落 None，wind_down 与 SleepBubble 仍正常。
    w.tick_idle_theater(MonoMs(4_300), 1_200);
    w.tick_ritual_cue(MonoMs(4_300), 1_200);
    w.tick_celebration_cue(&mut celeb, 1_200);
    w.tick_mood_spark_cue(&mut spark, 1_200);
    assert!(w.celebration_cue_snapshot(&celeb).is_none());
    assert!(matches!(
        w.wind_down_status(MonoMs(4_300)),
        WindDownStatus::Resting {
            kind: WindDownKind::Goodnight
        }
    ));
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::SleepBubble)
    );

    // 取消收尾后 SleepBubble 同步清理。
    let _ = w.cancel_wind_down();
    let _ = w.tick(MonoMs(4_400));
    assert_eq!(w.wind_down_status(MonoMs(4_400)), WindDownStatus::Idle);
    assert!(w.idle_theater_snapshot().is_none());
}

#[test]
fn all_gates_sweep_five_subsystems_immediately_without_resurrection() {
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
        let mut w = fresh_world(8210 + idx as u64);
        let mut celeb = CelebrationCueState::new();
        let mut spark = MoodSparkCueState::new();

        // 五方并行激活。
        let _ = w.start_wind_down(WindDownKind::MiddayNap, Some(1_000), MonoMs(0));
        let _ = w.tick(MonoMs(1_100));
        assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
        assert!(w.trigger_celebration_cue(&mut celeb, 820 + idx as u32));
        assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Playful));
        w.tick_celebration_cue(&mut celeb, 400);
        w.tick_mood_spark_cue(&mut spark, 200);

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
                    reason: "batch82_gate".into(),
                    now: MonoMs(1_500),
                });
                assert!(w.is_departing());
            }
        }

        // 即时抑制：无需等待下一拍，所有快照全部返回 None。
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(w.mood_spark_cue_snapshot(&spark).is_none());
        assert!(!w.trigger_celebration_cue(&mut celeb, 999));
        assert!(!w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Whimper));

        // 推进一拍清扫内部活动态。
        let _ = w.tick(MonoMs(1_600));
        w.tick_celebration_cue(&mut celeb, 100);
        w.tick_mood_spark_cue(&mut spark, 100);
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(w.mood_spark_cue_snapshot(&spark).is_none());

        // 恢复门控后不复活残留动画。
        match gate {
            GateCase::PasswordFocus => {
                assert_eq!(w.wind_down_status(MonoMs(1_600)), WindDownStatus::Idle);
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_700),
                });
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
                assert!(w.mood_spark_cue_snapshot(&spark).is_none());
            }
            GateCase::DoNotDisturb => {
                assert_eq!(
                    w.wind_down_status(MonoMs(1_600)),
                    WindDownStatus::Resting {
                        kind: WindDownKind::MiddayNap
                    }
                );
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
fn extreme_dt_sequence_keeps_all_five_subsystems_finite_and_bounded() {
    let mut w = fresh_world(8220);
    let mut celeb = CelebrationCueState::new();
    let mut spark = MoodSparkCueState::new();
    let mut needs = w.stats.needs();
    needs.hunger = RITUAL_CRAVING_HUNGER_THRESHOLD + 12.0;
    w.stats.restore_needs(needs);

    let dts = [0u64, 1, 16, 33, 180, 1_400, 3_200, 60_000, u64::MAX / 8];
    let mut now = 0u64;

    for round in 0..40u64 {
        let dt = dts[round as usize % dts.len()];
        now = now.saturating_add(dt);

        if round % 4 == 0 {
            let kind = MoodSparkCueKind::ALL[(round / 4) as usize % MoodSparkCueKind::ALL.len()];
            let _ = w.trigger_mood_spark_cue(&mut spark, kind);
        }
        if round % 5 == 0 {
            let _ = w.trigger_celebration_cue(&mut celeb, 2_000 + round as u32);
        }
        if round % 6 == 0 {
            let _ = w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(now));
        }
        if round == 20 {
            let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(now));
        }

        w.tick_idle_theater(MonoMs(now), dt);
        w.tick_ritual_cue(MonoMs(now), dt);
        w.tick_celebration_cue(&mut celeb, dt);
        w.tick_mood_spark_cue(&mut spark, dt);

        if let Some(s) = w.idle_theater_snapshot() {
            assert_unit_finite(s.phase, "idle_theater.phase");
            assert_unit_finite(s.intensity, "idle_theater.intensity");
        }
        if let Some(s) = w.ritual_cue_snapshot() {
            assert_unit_finite(s.phase, "ritual_cue.phase");
            assert_unit_finite(s.intensity, "ritual_cue.intensity");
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

#[test]
fn duplicate_triggers_preserve_active_spark_and_celebration() {
    let w = fresh_world(8230);
    let mut celeb = CelebrationCueState::new();
    let mut spark = MoodSparkCueState::new();

    assert!(w.trigger_celebration_cue(&mut celeb, 1357));
    assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Affection));

    w.tick_celebration_cue(&mut celeb, 600);
    w.tick_mood_spark_cue(&mut spark, 450);

    let celeb_before = w
        .celebration_cue_snapshot(&celeb)
        .expect("彩屑应处于播放中");
    let spark_before = w.mood_spark_cue_snapshot(&spark).expect("微光应处于播放中");

    // 激活期内穿插重复触发，不得覆盖原种子、情绪种类与相位进度。
    assert!(!w.trigger_celebration_cue(&mut celeb, 9999));
    assert!(!w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Whimper));

    let celeb_after = w.celebration_cue_snapshot(&celeb).expect("彩屑仍保留原态");
    let spark_after = w.mood_spark_cue_snapshot(&spark).expect("微光仍保留原态");
    assert_eq!(celeb_after, celeb_before);
    assert_eq!(spark_after, spark_before);

    // 两者到期后均可重新触发新状态。
    w.tick_mood_spark_cue(&mut spark, MOOD_SPARK_CUE_DURATION_MS);
    w.tick_celebration_cue(&mut celeb, CELEBRATION_CUE_DURATION_MS);
    assert!(w.mood_spark_cue_snapshot(&spark).is_none());
    assert!(w.celebration_cue_snapshot(&celeb).is_none());

    assert!(w.trigger_mood_spark_cue(&mut spark, MoodSparkCueKind::Playful));
    assert!(w.trigger_celebration_cue(&mut celeb, 2468));
    assert_eq!(
        w.mood_spark_cue_snapshot(&spark).map(|s| s.kind),
        Some(MoodSparkCueKind::Playful)
    );
    assert_eq!(
        w.celebration_cue_snapshot(&celeb).map(|s| s.seed),
        Some(2468)
    );
}
