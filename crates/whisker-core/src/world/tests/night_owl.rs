//! 熬夜、通宵守护与深夜静默关怀引擎的确定性单元测试（从 `treat_and_care.rs` 拆分）。

use crate::{
    geom::{Point, Rect},
    time::{LocalDay, MonoMs},
    world::{
        CARE_ALL_NIGHTER_COOLDOWN_MS, CARE_BEDTIME_COOLDOWN_MS, CARE_LATE_NIGHT_ACTIVE_MINS,
        CARE_NUDGE_COOLDOWN_MS, CARE_SEDENTARY_THRESHOLD_MINS, CareNudgeEngine, CareNudgeInput,
        CareNudgeKind, CareQuietGates, CareTone, NightOwlConfig, NightOwlTier, World,
        classify_night_owl,
    },
};

fn test_world() -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(220, 220);
    let pos = Point::new(900, 1080 - 220);
    let mut w = World::new(pos, size, work, 2026_0930);
    w.handle(crate::event::Event::Tick { now: MonoMs(1_000) });
    w
}

#[test]
fn care_nudge_handles_sedentary_late_night_cooldown_and_quiet_gates() {
    let mut engine = CareNudgeEngine::new();
    let ordinary_day = LocalDay(20_260_415);

    // 1. 连续工作 89 分钟未达阈值 -> None。
    assert_eq!(
        engine.evaluate(CareNudgeInput {
            today: ordinary_day,
            local_hour: 15,
            local_minute: 0,
            adopted_day: None,
            continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS - 1,
            now: MonoMs(10_000),
            gates: CareQuietGates::default(),
        }),
        None
    );

    // 2. 五类静默门控全部拦截且不消耗冷却计时。
    let gate_cases = [
        CareQuietGates {
            fullscreen: true,
            ..Default::default()
        },
        CareQuietGates {
            meeting: true,
            ..Default::default()
        },
        CareQuietGates {
            pomodoro_quiet_focus: true,
            ..Default::default()
        },
        CareQuietGates {
            do_not_disturb: true,
            ..Default::default()
        },
        CareQuietGates {
            password_focus: true,
            ..Default::default()
        },
    ];
    for gates in gate_cases {
        assert_eq!(
            engine.evaluate(CareNudgeInput {
                today: ordinary_day,
                local_hour: 23,
                local_minute: 45,
                adopted_day: None,
                continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS + 30,
                now: MonoMs(20_000),
                gates,
            }),
            None,
            "静默门控 {gates:?} 下必须保持静默"
        );
    }
    assert_eq!(engine.last_care_at(), None);

    // 3. 门控解除后，连续专注满 90 分钟弹出久坐喝水/拉伸关怀。
    let sedentary = engine.evaluate(CareNudgeInput {
        today: ordinary_day,
        local_hour: 15,
        local_minute: 30,
        adopted_day: None,
        continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS,
        now: MonoMs(100_000),
        gates: CareQuietGates::default(),
    });
    assert_eq!(
        sedentary.map(|n| n.kind),
        Some(CareNudgeKind::SedentaryBreak)
    );

    // 4. 60 分钟长冷却内即便进入深夜也不刷屏。
    assert_eq!(
        engine.evaluate(CareNudgeInput {
            today: ordinary_day,
            local_hour: 23,
            local_minute: 45,
            adopted_day: None,
            continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS + 40,
            now: MonoMs(100_000 + CARE_NUDGE_COOLDOWN_MS - 1),
            gates: CareQuietGates::default(),
        }),
        None
    );

    // 5. 冷却满 60 分钟后，深夜（23:30+ 或 <04:00）高频活动触发早睡关怀。
    let late = engine.evaluate(CareNudgeInput {
        today: ordinary_day,
        local_hour: 23,
        local_minute: 30,
        adopted_day: None,
        continuous_active_mins: CARE_LATE_NIGHT_ACTIVE_MINS,
        now: MonoMs(100_000 + CARE_NUDGE_COOLDOWN_MS),
        gates: CareQuietGates::default(),
    });
    assert_eq!(late.map(|n| n.kind), Some(CareNudgeKind::LateNightRest));

    // 6. 凌晨 02:10 冷却再次满 60 分钟后升级为通宵守护档，且 World::care_quiet_gates 同步反映全屏/勿扰/密码框。
    let late2 = engine.evaluate(CareNudgeInput {
        today: LocalDay(20_260_416),
        local_hour: 2,
        local_minute: 10,
        adopted_day: None,
        continuous_active_mins: CARE_LATE_NIGHT_ACTIVE_MINS,
        now: MonoMs(100_000 + 2 * CARE_NUDGE_COOLDOWN_MS),
        gates: CareQuietGates::default(),
    });
    assert_eq!(late2.map(|n| n.kind), Some(CareNudgeKind::AllNighterGuard));

    let mut w = test_world();
    assert!(!w.care_quiet_gates().is_quiet());
    w.set_do_not_disturb(true);
    assert!(w.care_quiet_gates().do_not_disturb);
    assert!(w.care_quiet_gates().is_quiet());
}

#[test]
fn night_owl_tiers_caps_cross_midnight_and_tone_tuning() {
    assert_eq!(classify_night_owl(23, 29, Some((23, 30))), None);
    assert_eq!(
        classify_night_owl(23, 30, Some((23, 30))),
        Some(NightOwlTier::Bedtime)
    );
    assert_eq!(
        classify_night_owl(1, 59, Some((23, 30))),
        Some(NightOwlTier::Bedtime)
    );
    assert_eq!(
        classify_night_owl(2, 0, Some((23, 30))),
        Some(NightOwlTier::AllNighter)
    );
    assert_eq!(
        classify_night_owl(5, 30, Some((23, 30))),
        Some(NightOwlTier::AllNighter)
    );
    assert_eq!(classify_night_owl(5, 31, Some((23, 30))), None);
    assert_eq!(classify_night_owl(23, 45, None), None);
    assert_eq!(classify_night_owl(0, 29, Some((0, 30))), None);
    assert_eq!(
        classify_night_owl(0, 30, Some((0, 30))),
        Some(NightOwlTier::Bedtime)
    );

    let mut engine = CareNudgeEngine::new();
    let cfg = NightOwlConfig {
        bedtime: Some((23, 0)),
        tone: CareTone::Clingy,
        mood_score: 0.3,
    };
    let (d1, d2) = (LocalDay(20_260_510), LocalDay(20_260_511));
    let inp = |today, h, m, mins, now| CareNudgeInput {
        today,
        local_hour: h,
        local_minute: m,
        adopted_day: None,
        continuous_active_mins: mins,
        now: MonoMs(now),
        gates: CareQuietGates::default(),
    };
    let b1 = engine
        .evaluate_with_night_owl(inp(d1, 23, 10, CARE_LATE_NIGHT_ACTIVE_MINS, 10_000), cfg)
        .expect("首次熬夜应触发");
    assert_eq!(b1.kind, CareNudgeKind::LateNightRest);
    assert!(b1.message.contains("心疼"), "{}", b1.message);
    assert_eq!(engine.bedtime_count(), 1);

    let t2 = 10_000 + CARE_NUDGE_COOLDOWN_MS;
    assert_eq!(
        engine
            .evaluate_with_night_owl(inp(d2, 0, 20, 30, t2), cfg)
            .map(|n| n.kind),
        Some(CareNudgeKind::LateNightRest)
    );
    assert_eq!(engine.bedtime_count(), 2);
    assert!(
        engine
            .evaluate_with_night_owl(inp(d2, 1, 30, 90, t2 + CARE_NUDGE_COOLDOWN_MS), cfg)
            .is_none()
    );

    let t_an1 = t2 + CARE_BEDTIME_COOLDOWN_MS + 10_000;
    let an1 = engine
        .evaluate_with_night_owl(inp(d2, 2, 15, 90, t_an1), cfg)
        .expect("进入凌晨深水区应触发通宵守护档");
    assert_eq!(an1.kind, CareNudgeKind::AllNighterGuard);
    assert_eq!(engine.all_nighter_count(), 1);
    assert!(
        engine
            .evaluate_with_night_owl(
                inp(d2, 3, 0, 120, t_an1 + CARE_ALL_NIGHTER_COOLDOWN_MS - 1),
                cfg
            )
            .is_none()
    );
}
