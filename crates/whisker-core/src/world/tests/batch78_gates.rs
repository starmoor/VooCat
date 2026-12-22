//! Batch 78 跨特性联合回归：验证 `wind_down`、`idle_theater` 与 `ritual_cue` 在交错切换、全局静默门控与长时极端节拍推进下零冲突、零泄漏、零状态卡死。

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
fn wind_down_resting_drives_sleep_bubble_and_cancel_cleans_up() {
    let mut w = fresh_world(7801);
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(2_000), MonoMs(0));

    // Counting 阶段尚未进入 Resting，不应提前吹泡泡。
    let _ = w.tick(MonoMs(1_000));
    assert!(matches!(
        w.wind_down_status(MonoMs(1_000)),
        WindDownStatus::Counting { .. }
    ));
    assert!(w.idle_theater_snapshot().is_none());

    // 推进至 Resting 后 SleepBubble 正常触发且相位推进。
    let _ = w.tick(MonoMs(2_100));
    assert!(matches!(
        w.wind_down_status(MonoMs(2_100)),
        WindDownStatus::Resting {
            kind: WindDownKind::Goodnight
        }
    ));
    let s1 = w
        .idle_theater_snapshot()
        .expect("Resting 态应触发 SleepBubble");
    assert_eq!(s1.kind, WorldIdleTheaterKind::SleepBubble);
    assert_unit_finite(s1.phase, "sleep_bubble.phase");
    assert_unit_finite(s1.intensity, "sleep_bubble.intensity");

    w.tick_idle_theater(MonoMs(3_100), 1_000);
    let s2 = w
        .idle_theater_snapshot()
        .expect("SleepBubble 相位推进期间应保持可见");
    assert!(s2.phase > s1.phase);

    // 取消晚安收尾后状态干净回收，不再滞留 SleepBubble。
    let _ = w.cancel_wind_down();
    assert_eq!(w.wind_down_status(MonoMs(3_200)), WindDownStatus::Idle);
    let _ = w.tick(MonoMs(3_300));
    assert!(w.idle_theater_snapshot().is_none());
}

#[test]
fn global_silent_and_privacy_gates_sweep_all_three_subsystems() {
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
        let mut w = fresh_world(7810 + idx as u64);

        // 同时激活 wind_down(Resting)、idle_theater(SleepBubble) 与 ritual_cue(BathShake)。
        let _ = w.start_wind_down(WindDownKind::MiddayNap, Some(1_000), MonoMs(0));
        let _ = w.tick(MonoMs(1_100));
        assert!(w.idle_theater_snapshot().is_some());
        assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(1_100)));
        assert!(w.ritual_cue_snapshot().is_some());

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
                    reason: "batch78_gate".into(),
                    now: MonoMs(1_200),
                });
                assert!(w.is_departing());
            }
        }

        // 即时抑制：无需等待下一拍，对外快照必须立刻返回 None。
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());

        // 推进一拍后内部活动态也被清空，无滞留态。
        let _ = w.tick(MonoMs(1_300));
        assert!(w.idle_theater_snapshot().is_none());
        assert!(w.ritual_cue_snapshot().is_none());

        // 密码框与拖拽拎起中断时 wind_down 亦应退出；免打扰保持静默 Resting（不弹气泡/叠层）。
        match gate {
            GateCase::PasswordFocus | GateCase::DragHeld => {
                assert_eq!(w.wind_down_status(MonoMs(1_300)), WindDownStatus::Idle);
            }
            GateCase::DoNotDisturb => {
                assert_eq!(
                    w.wind_down_status(MonoMs(1_300)),
                    WindDownStatus::Resting {
                        kind: WindDownKind::MiddayNap
                    }
                );
            }
            GateCase::Departing => {}
        }

        // 恢复门控后不应凭空复活旧的 BathShake / SleepBubble 残留快照。
        match gate {
            GateCase::PasswordFocus => {
                let _ = w.handle(Event::PasswordFocus {
                    focused: false,
                    now: MonoMs(1_400),
                });
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
            }
            GateCase::DoNotDisturb => {
                w.set_do_not_disturb(false);
                assert!(w.idle_theater_snapshot().is_none());
                assert!(w.ritual_cue_snapshot().is_none());
            }
            GateCase::DragHeld | GateCase::Departing => {}
        }
    }
}

#[test]
fn ritual_cue_coexists_with_idle_theater_and_preserves_craving_cooldown() {
    let mut w = fresh_world(7820);
    let mut needs = w.stats.needs();
    needs.hunger = RITUAL_CRAVING_HUNGER_THRESHOLD + 8.0;
    w.stats.restore_needs(needs);

    // 先触发并自然结束一次 CravingPeek，使其进入 90s 冷却期。
    let mut now = 0u64;
    w.tick_idle_theater(MonoMs(now), 0);
    w.tick_ritual_cue(MonoMs(now), 0);
    now += RITUAL_CRAVING_IDLE_TRIGGER_MS;
    w.tick_idle_theater(MonoMs(now), RITUAL_CRAVING_IDLE_TRIGGER_MS);
    w.tick_ritual_cue(MonoMs(now), RITUAL_CRAVING_IDLE_TRIGGER_MS);
    assert_eq!(
        w.ritual_cue_snapshot().map(|s| s.kind),
        Some(RitualCueKind::CravingPeek)
    );

    now += RITUAL_CRAVING_PEEK_MS;
    w.tick_idle_theater(MonoMs(now), RITUAL_CRAVING_PEEK_MS);
    w.tick_ritual_cue(MonoMs(now), RITUAL_CRAVING_PEEK_MS);
    assert!(w.ritual_cue_snapshot().is_none());

    // 在 CravingPeek 冷却期内显式触发 BathShake 与 TowelRub，不应破坏 idle_theater。
    assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(now)));
    // 此时累计闲置 18_200ms，再推进 1_800ms 正好到达 TinyBug 触发线 20_000ms。
    now += RITUAL_BATH_SHAKE_MS;
    w.tick_idle_theater(MonoMs(now), RITUAL_BATH_SHAKE_MS);
    w.tick_ritual_cue(MonoMs(now), RITUAL_BATH_SHAKE_MS);
    assert!(w.ritual_cue_snapshot().is_none());
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::TinyBug)
    );

    // 再显式触发 TowelRub，结束后平滑回落 None，且 CravingPeek 冷却仍然有效。
    assert!(w.start_ritual_cue(RitualCueKind::TowelRub, MonoMs(now)));
    now += RITUAL_TOWEL_RUB_MS;
    w.tick_idle_theater(MonoMs(now), RITUAL_TOWEL_RUB_MS);
    w.tick_ritual_cue(MonoMs(now), RITUAL_TOWEL_RUB_MS);
    assert!(w.ritual_cue_snapshot().is_none());
    assert_eq!(
        w.idle_theater_snapshot().map(|s| s.kind),
        Some(WorldIdleTheaterKind::TinyBug)
    );

    // 冷却期内推进 30s 仍不应再次触发 CravingPeek。
    now += 30_000;
    w.tick_ritual_cue(MonoMs(now), 30_000);
    assert!(w.ritual_cue_snapshot().is_none());

    // 冷却结束后重新满 15s 闲置应正常再次触发 CravingPeek。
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

#[test]
fn long_run_extreme_dt_keeps_all_phases_and_intensities_finite_and_bounded() {
    let mut w = fresh_world(7830);
    let mut needs = w.stats.needs();
    needs.hunger = RITUAL_CRAVING_HUNGER_THRESHOLD + 10.0;
    w.stats.restore_needs(needs);

    let dt_pattern = [
        0u64,
        1,
        16,
        33,
        100,
        500,
        1_000,
        4_200,
        15_000,
        60_000,
        u64::MAX / 8,
    ];
    let mut now = 0u64;

    // 清醒态交错推进多分钟与极端 dt。
    for round in 0..30u64 {
        let dt = dt_pattern[round as usize % dt_pattern.len()];
        now = now.saturating_add(dt);
        if round % 7 == 0 {
            let _ = w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(now));
        } else if round % 11 == 0 {
            let _ = w.start_ritual_cue(RitualCueKind::TowelRub, MonoMs(now));
        }
        w.tick_idle_theater(MonoMs(now), dt);
        w.tick_ritual_cue(MonoMs(now), dt);

        if let Some(s) = w.idle_theater_snapshot() {
            assert_unit_finite(s.phase, "awake idle_theater.phase");
            assert_unit_finite(s.intensity, "awake idle_theater.intensity");
        }
        if let Some(s) = w.ritual_cue_snapshot() {
            assert_unit_finite(s.phase, "awake ritual_cue.phase");
            assert_unit_finite(s.intensity, "awake ritual_cue.intensity");
        }
    }

    // 切入睡眠/晚安 Resting 后继续以极端 dt 推进。
    let _ = w.start_wind_down(WindDownKind::Goodnight, Some(1_000), MonoMs(now));
    let _ = w.tick(MonoMs(now.saturating_add(1_100)));
    now = now.saturating_add(1_100);
    for round in 0..20u64 {
        let dt = dt_pattern[round as usize % dt_pattern.len()];
        now = now.saturating_add(dt);
        w.tick_idle_theater(MonoMs(now), dt);
        w.tick_ritual_cue(MonoMs(now), dt);

        if let Some(s) = w.idle_theater_snapshot() {
            assert_unit_finite(s.phase, "resting idle_theater.phase");
            assert_unit_finite(s.intensity, "resting idle_theater.intensity");
        }
        if let Some(s) = w.ritual_cue_snapshot() {
            assert_unit_finite(s.phase, "resting ritual_cue.phase");
            assert_unit_finite(s.intensity, "resting ritual_cue.intensity");
        }
    }
}
