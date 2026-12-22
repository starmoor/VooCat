//! Batch 80 四大陪伴信号子系统联合回归：覆盖 `wind_down`、`idle_theater`、`ritual_cue` 与 `celebration_cue` 并行激活、全门控一键清扫、极端节拍稳定性及冷却幂等性。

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
fn four_subsystems_coexist_independently_and_celebration_finishes_cleanly() {
    let mut w = fresh_world(8001);
    let mut celeb = CelebrationCueState::new();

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

    // 同步触发 BathShake 与轻庆祝彩屑，验证四者各自独立推进。
    assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
    assert!(w.trigger_celebration_cue(&mut celeb, 0xCAFE_8001));
    assert_eq!(
        w.ritual_cue_snapshot().map(|s| s.kind),
        Some(RitualCueKind::BathShake)
    );
    assert_eq!(
        w.celebration_cue_snapshot(&celeb).map(|s| s.seed),
        Some(0xCAFE_8001)
    );

    // 推进 800ms：四者全部仍处于有效推进态。
    w.tick_idle_theater(MonoMs(1_900), 800);
    w.tick_ritual_cue(MonoMs(1_900), 800);
    w.tick_celebration_cue(&mut celeb, 800);
    let idle_mid = w.idle_theater_snapshot().expect("SleepBubble 应保持活跃");
    let ritual_mid = w.ritual_cue_snapshot().expect("BathShake 应保持活跃");
    let celeb_mid = w.celebration_cue_snapshot(&celeb).expect("彩屑应保持活跃");
    assert_eq!(idle_mid.kind, WorldIdleTheaterKind::SleepBubble);
    assert_eq!(ritual_mid.kind, RitualCueKind::BathShake);
    assert_eq!(celeb_mid.seed, 0xCAFE_8001);
    assert_unit_finite(idle_mid.phase, "idle_mid.phase");
    assert_unit_finite(ritual_mid.phase, "ritual_mid.phase");
    assert_unit_finite(celeb_mid.phase, "celeb_mid.phase");

    // 推进至 BathShake 结束（再加 1_200ms），彩屑与 SleepBubble 不受影响。
    w.tick_idle_theater(MonoMs(3_100), 1_200);
    w.tick_ritual_cue(MonoMs(3_100), 1_200);
    w.tick_celebration_cue(&mut celeb, 1_200);
    assert!(w.ritual_cue_snapshot().is_none());
    assert!(w.idle_theater_snapshot().is_some());
    assert!(w.celebration_cue_snapshot(&celeb).is_some());

    // 推进至轻庆祝满 3_200ms（再加 1_200ms），彩屑干净回落 None，wind_down 与 SleepBubble 仍正常。
    w.tick_idle_theater(MonoMs(4_300), 1_200);
    w.tick_ritual_cue(MonoMs(4_300), 1_200);
    w.tick_celebration_cue(&mut celeb, 1_200);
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
fn all_gates_sweep_four_subsystems_immediately_without_resurrection() {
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
        let mut w = fresh_world(8010 + idx as u64);
        let mut celeb = CelebrationCueState::new();

        // 四方并行激活。
        let _ = w.start_wind_down(WindDownKind::MiddayNap, Some(1_000), MonoMs(0));
        let _ = w.tick(MonoMs(1_100));
        assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
        assert!(w.trigger_celebration_cue(&mut celeb, 800 + idx as u32));
        w.tick_celebration_cue(&mut celeb, 400);

        assert!(w.idle_theater_snapshot().is_some());
        assert!(w.ritual_cue_snapshot().is_some());
        assert!(w.celebration_cue_snapshot(&celeb).is_some());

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
                    reason: "batch80_gate".into(),
                    now: MonoMs(1_500),
                });
                assert!(w.is_departing());
            }
        }

        // 即时抑制：无需等待下一拍，所有快照全部返回 None。
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());
        assert!(!w.trigger_celebration_cue(&mut celeb, 999));

        // 推进一拍清扫内部活动态。
        let _ = w.tick(MonoMs(1_600));
        w.tick_celebration_cue(&mut celeb, 100);
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());
        assert!(w.celebration_cue_snapshot(&celeb).is_none());

        // 按各子系统既有契约校验 wind_down 回收。
        match gate {
            GateCase::PasswordFocus | GateCase::DragHeld => {
                assert_eq!(w.wind_down_status(MonoMs(1_600)), WindDownStatus::Idle);
            }
            GateCase::DoNotDisturb => {
                assert_eq!(
                    w.wind_down_status(MonoMs(1_600)),
                    WindDownStatus::Resting {
                        kind: WindDownKind::MiddayNap
                    }
                );
            }
            GateCase::Departing => {}
        }

        // 恢复门控后不复活旧的动画残留。
        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_700),
                });
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
                assert!(w.celebration_cue_snapshot(&celeb).is_none());
            }
            GateCase::DragHeld | GateCase::Departing => {
                assert!(celeb.snapshot().is_none());
            }
        }
    }
}

#[test]
fn extreme_dt_sequence_keeps_all_four_subsystems_finite_and_bounded() {
    let mut w = fresh_world(8020);
    let mut celeb = CelebrationCueState::new();
    let mut needs = w.stats.needs();
    needs.hunger = RITUAL_CRAVING_HUNGER_THRESHOLD + 12.0;
    w.stats.restore_needs(needs);

    let dts = [0u64, 1, 16, 33, 250, 1_000, 3_200, 60_000, u64::MAX / 8];
    let mut now = 0u64;

    for round in 0..40u64 {
        let dt = dts[round as usize % dts.len()];
        now = now.saturating_add(dt);

        if round % 5 == 0 {
            let _ = w.trigger_celebration_cue(&mut celeb, 1_000 + round as u32);
        }
        if round % 6 == 0 {
            let _ = w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(now));
        } else if round % 9 == 0 {
            let _ = w.start_ritual_cue(RitualCueKind::TowelRub, MonoMs(now));
        }
        if round == 20 {
            let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(now));
        }

        w.tick_idle_theater(MonoMs(now), dt);
        w.tick_ritual_cue(MonoMs(now), dt);
        w.tick_celebration_cue(&mut celeb, dt);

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
    }
}

#[test]
fn duplicate_triggers_and_craving_cooldown_stay_idempotent() {
    let mut w = fresh_world(8030);
    let mut celeb = CelebrationCueState::new();
    let mut needs = w.stats.needs();
    needs.hunger = RITUAL_CRAVING_HUNGER_THRESHOLD + 6.0;
    w.stats.restore_needs(needs);

    // 激活轻庆祝并在中段重复触发，种子与相位必须保持不变。
    assert!(w.trigger_celebration_cue(&mut celeb, 4242));
    w.tick_celebration_cue(&mut celeb, 1_000);
    let celeb_before = w
        .celebration_cue_snapshot(&celeb)
        .expect("彩屑应处于播放中");
    assert!(!w.trigger_celebration_cue(&mut celeb, 9999));
    let celeb_after = w
        .celebration_cue_snapshot(&celeb)
        .expect("重复触发后仍保留原态");
    assert_eq!(celeb_after.seed, celeb_before.seed);
    assert_eq!(celeb_after.phase, celeb_before.phase);
    assert_eq!(celeb_after.intensity, celeb_before.intensity);

    // 触发并自然结束一次 CravingPeek，进入 90s 冷却窗口。
    let mut now = 0u64;
    w.tick_ritual_cue(MonoMs(now), 0);
    now += RITUAL_CRAVING_IDLE_TRIGGER_MS;
    w.tick_ritual_cue(MonoMs(now), RITUAL_CRAVING_IDLE_TRIGGER_MS);
    assert_eq!(
        w.ritual_cue_snapshot().map(|s| s.kind),
        Some(RitualCueKind::CravingPeek)
    );
    now += RITUAL_CRAVING_PEEK_MS;
    w.tick_ritual_cue(MonoMs(now), RITUAL_CRAVING_PEEK_MS);
    assert!(w.ritual_cue_snapshot().is_none());

    // 冷却窗口内即使重复显式触发 BathShake 并等待彩屑结束，CravingPeek 冷却边界依然生效。
    assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(now)));
    now += RITUAL_BATH_SHAKE_MS;
    w.tick_ritual_cue(MonoMs(now), RITUAL_BATH_SHAKE_MS);
    w.tick_celebration_cue(&mut celeb, CELEBRATION_CUE_DURATION_MS);
    assert!(w.ritual_cue_snapshot().is_none());
    assert!(w.celebration_cue_snapshot(&celeb).is_none());

    now += 40_000;
    w.tick_ritual_cue(MonoMs(now), 40_000);
    assert!(w.ritual_cue_snapshot().is_none());

    // 冷却期结束后重新累计满闲置触发线，应再次出现 CravingPeek。
    now += RITUAL_CRAVING_COOLDOWN_MS + RITUAL_CRAVING_IDLE_TRIGGER_MS;
    w.tick_ritual_cue(
        MonoMs(now),
        RITUAL_CRAVING_COOLDOWN_MS + RITUAL_CRAVING_IDLE_TRIGGER_MS,
    );
    assert_eq!(
        w.ritual_cue_snapshot().map(|s| s.kind),
        Some(RitualCueKind::CravingPeek)
    );
}
