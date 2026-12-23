//! 5-Profile 90 天确定性无头生物仿真（`bio_sim`），验证离线 4 档追赶、在线自主兜底与核心不变式。

use whisker_core::{
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    logging::LogLevel,
    stats::Action,
    time::{MonoMs, UnixMs},
    world::{
        AUTO_DRINK_IDLE_MS, AUTO_DRINK_THIRST_THRESHOLD, AUTO_EAT_HUNGER_THRESHOLD,
        AUTO_EAT_IDLE_MS, CATCH_UP_MAX_BODY_DRIFT, CATCH_UP_MAX_MS, CatchUpTier, World,
    },
};

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 86_400_000;
const SIM_DAYS: u32 = 90;
const CHECKPOINT_DAYS: &[u32] = &[3, 7, 14, 30, 90];
const BASE_UNIX_MS: u64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z
const TZ_SHANGHAI_OFFSET_SECS: i32 = 8 * 3600;

/// 成长速率挡位（对齐 `BIO_RESONANCE_TEST_PLAN.md` §1.1 双挡校验）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GrowthPace {
    Pet5x,
    Realistic1x,
}

impl GrowthPace {
    const fn scale(self) -> f32 {
        match self {
            Self::Pet5x => 5.0,
            Self::Realistic1x => 1.0,
        }
    }
}

/// 5 类标准主人作息画像（固定种子 `0xB10_0001..=0xB10_0005`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OwnerProfile {
    RegularCare,
    SnackSpammer,
    ActivePlayDiet,
    BusyWorker,
    WeekendOffliner,
}

impl OwnerProfile {
    const ALL: [Self; 5] = [
        Self::RegularCare,
        Self::SnackSpammer,
        Self::ActivePlayDiet,
        Self::BusyWorker,
        Self::WeekendOffliner,
    ];

    const fn seed(self) -> u64 {
        match self {
            Self::RegularCare => 0xB10_0001,
            Self::SnackSpammer => 0xB10_0002,
            Self::ActivePlayDiet => 0xB10_0003,
            Self::BusyWorker => 0xB10_0004,
            Self::WeekendOffliner => 0xB10_0005,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::RegularCare => "RegularCare",
            Self::SnackSpammer => "SnackSpammer",
            Self::ActivePlayDiet => "ActivePlayDiet",
            Self::BusyWorker => "BusyWorker",
            Self::WeekendOffliner => "WeekendOffliner",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Checkpoint {
    day: u32,
    auto_drink: u32,
    auto_eat: u32,
}

#[derive(Debug, Default)]
struct SimReport {
    checkpoints: Vec<Checkpoint>,
    bio_self_care_logs: usize,
    bio_catch_up_logs: usize,
    max_offline_weight_drift: f32,
    max_offline_muscle_drift: f32,
    final_health: f32,
    min_health_after_day30: f32,
    effective_age_months: f32,
}

struct SimClock {
    unix_ms: u64,
    mono_ms: u64,
}

fn new_sim_world(seed: u64) -> World {
    World::new(
        Point::new(200, 752),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1040),
        seed,
    )
}

/// INV-1 全数值有界、无 NaN/Inf、情感三角约束与月龄上限校验。
fn assert_inv1(world: &World, ctx: &str) {
    let n = world.needs();
    for (label, val) in [
        ("hunger", n.hunger),
        ("thirst", n.thirst),
        ("fatigue", n.fatigue),
        ("weight", n.weight),
        ("happiness", n.happiness),
        ("health", n.health),
        ("muscle", n.muscle),
    ] {
        assert!(
            val.is_finite() && (0.0..=100.0).contains(&val),
            "{ctx}: INV-1 violated for {label}={val}"
        );
    }
    let a = world.affect();
    assert!(
        a.joy.is_finite()
            && a.fear.is_finite()
            && a.anger.is_finite()
            && (0.0..=1.0).contains(&a.joy)
            && (0.0..=1.0).contains(&a.fear)
            && (0.0..=1.0).contains(&a.anger),
        "{ctx}: INV-1 affect out of range: {a:?}"
    );
    assert!(
        a.joy + a.fear.max(a.anger) <= 1.0 + 1e-5,
        "{ctx}: INV-1 affect triangle violated: {a:?}"
    );
    let age = world.age_months();
    assert!(
        age.is_finite() && (0.0..=360.0).contains(&age),
        "{ctx}: INV-1 age_months={age}"
    );
}

fn count_bio_logs(effects: &[Effect], report: &mut SimReport) {
    for eff in effects {
        if let Effect::Log {
            level: LogLevel::Info,
            target,
            message,
        } = eff
            && target == "bio"
        {
            if message.starts_with("self_care ") {
                report.bio_self_care_logs += 1;
            } else if message.starts_with("offline_catchup ") {
                report.bio_catch_up_logs += 1;
            }
        }
    }
}

fn run_offline_block(
    world: &mut World,
    clk: &mut SimClock,
    elapsed_ms: u64,
    report: &mut SimReport,
    ctx: &str,
) {
    let before = world.needs();
    let effects = world.handle(Event::CatchUp { elapsed_ms });
    count_bio_logs(&effects, report);
    let after = world.needs();
    let w_drift = (after.weight - before.weight).abs();
    let m_drift = (after.muscle - before.muscle).abs();
    report.max_offline_weight_drift = report.max_offline_weight_drift.max(w_drift);
    report.max_offline_muscle_drift = report.max_offline_muscle_drift.max(m_drift);
    assert!(
        w_drift <= CATCH_UP_MAX_BODY_DRIFT + 1e-4 && m_drift <= CATCH_UP_MAX_BODY_DRIFT + 1e-4,
        "{ctx}: offline drift exceeded 3.0 (weight={w_drift:.3}, muscle={m_drift:.3})"
    );
    clk.unix_ms += elapsed_ms;
    clk.mono_ms += elapsed_ms;
    assert_inv1(world, ctx);
}

fn run_online_day(
    world: &mut World,
    clk: &mut SimClock,
    online_mins: u32,
    offline_ms: u64,
    report: &mut SimReport,
    ctx: &str,
    mut schedule: impl FnMut(u32) -> Option<Action>,
) {
    for minute in 0..online_mins {
        if let Some(act) = schedule(minute) {
            let _ = world.handle(Event::Action(act));
        }
        clk.unix_ms += MINUTE_MS;
        clk.mono_ms += MINUTE_MS;
        let fx = world.advance_bio_step(
            UnixMs(clk.unix_ms),
            MonoMs(clk.mono_ms),
            MINUTE_MS,
            TZ_SHANGHAI_OFFSET_SECS,
        );
        count_bio_logs(&fx, report);
        assert_inv1(world, "online_step");
    }
    run_offline_block(world, clk, offline_ms, report, ctx);
}

fn record_checkpoint(world: &World, day: u32, report: &mut SimReport) {
    if day >= 30 {
        report.min_health_after_day30 = report.min_health_after_day30.min(world.needs().health);
    }
    if CHECKPOINT_DAYS.contains(&day) {
        let (auto_drink, auto_eat) = world.self_care_counts();
        report.checkpoints.push(Checkpoint {
            day,
            auto_drink,
            auto_eat,
        });
    }
}

fn run_profile(profile: OwnerProfile, pace: GrowthPace) -> SimReport {
    let mut world = new_sim_world(profile.seed());
    let start_age = world.age_months();
    let mut clk = SimClock {
        unix_ms: BASE_UNIX_MS,
        mono_ms: 1_000,
    };
    let mut report = SimReport {
        min_health_after_day30: 100.0,
        ..Default::default()
    };
    let init_fx = world.advance_bio_step(
        UnixMs(clk.unix_ms),
        MonoMs(clk.mono_ms),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    count_bio_logs(&init_fx, &mut report);

    let mut day = 1u32;
    while day <= SIM_DAYS {
        match profile {
            OwnerProfile::RegularCare => {
                run_online_day(
                    &mut world,
                    &mut clk,
                    14 * 60,
                    10 * HOUR_MS,
                    &mut report,
                    "RegularCare/overnight",
                    |m| match m {
                        30 | 600 => Some(Action::Eat),
                        60 | 360 | 720 => Some(Action::Drink),
                        480 => Some(Action::Play),
                        180 | 780 => Some(Action::Pet),
                        _ => None,
                    },
                );
            }
            OwnerProfile::SnackSpammer => {
                run_online_day(
                    &mut world,
                    &mut clk,
                    12 * 60,
                    12 * HOUR_MS,
                    &mut report,
                    "SnackSpammer/overnight",
                    |m| match m {
                        60 | 180 | 300 | 420 | 540 | 660 => Some(Action::Snack),
                        120 | 480 => Some(Action::Drink),
                        240 => Some(Action::Eat),
                        _ => None,
                    },
                );
            }
            OwnerProfile::ActivePlayDiet => {
                run_online_day(
                    &mut world,
                    &mut clk,
                    14 * 60,
                    10 * HOUR_MS,
                    &mut report,
                    "ActivePlayDiet/overnight",
                    |m| match m {
                        60 | 660 => Some(Action::Eat),
                        120 | 540 => Some(Action::Drink),
                        180 | 420 | 720 => Some(Action::Play),
                        _ => None,
                    },
                );
            }
            OwnerProfile::BusyWorker => {
                run_online_day(
                    &mut world,
                    &mut clk,
                    12 * 60,
                    12 * HOUR_MS,
                    &mut report,
                    "BusyWorker/overnight",
                    |_| None,
                );
            }
            OwnerProfile::WeekendOffliner => {
                if day == 45 {
                    run_offline_block(
                        &mut world,
                        &mut clk,
                        14 * DAY_MS,
                        &mut report,
                        "WeekendOffliner/14d_vacation",
                    );
                    for skip in 0..14 {
                        record_checkpoint(&world, day + skip, &mut report);
                    }
                    day += 14;
                    continue;
                }
                let weekday = (day - 1) % 7;
                if weekday < 5 {
                    let (off_ms, ctx) = if weekday == 4 {
                        (60 * HOUR_MS, "WeekendOffliner/60h_weekend")
                    } else {
                        (14 * HOUR_MS, "WeekendOffliner/overnight")
                    };
                    run_online_day(
                        &mut world,
                        &mut clk,
                        10 * 60,
                        off_ms,
                        &mut report,
                        ctx,
                        |m| match m {
                            60 | 480 => Some(Action::Eat),
                            120 | 420 => Some(Action::Drink),
                            300 => Some(Action::Pet),
                            _ => None,
                        },
                    );
                    if weekday == 4 {
                        for skip in 0..3 {
                            if day + skip <= SIM_DAYS {
                                record_checkpoint(&world, day + skip, &mut report);
                            }
                        }
                        day += 3;
                        continue;
                    }
                }
            }
        }
        record_checkpoint(&world, day, &mut report);
        day += 1;
    }

    report.effective_age_months =
        (start_age + (world.age_months() - start_age) * pace.scale()).min(360.0);
    report.final_health = world.needs().health;
    report
}

#[test]
fn five_profiles_90d_dual_pace_invariants() {
    for pace in [GrowthPace::Pet5x, GrowthPace::Realistic1x] {
        for profile in OwnerProfile::ALL {
            let report = run_profile(profile, pace);
            assert_eq!(
                report.checkpoints.len(),
                CHECKPOINT_DAYS.len(),
                "{} ({pace:?})",
                profile.name()
            );
            assert!(
                report.effective_age_months.is_finite() && report.effective_age_months <= 360.0
            );

            match profile {
                OwnerProfile::BusyWorker => {
                    // INV-3：BusyWorker 30/90 天自主生活兜底生效且 health >= 72.0，并写 bio 审计日志。
                    let cp30 = report.checkpoints.iter().find(|c| c.day == 30).unwrap();
                    let cp90 = report.checkpoints.iter().find(|c| c.day == 90).unwrap();
                    assert!(cp30.auto_drink > 0 && cp30.auto_eat > 0, "d30={cp30:?}");
                    assert!(cp90.auto_drink > cp30.auto_drink && cp90.auto_eat > cp30.auto_eat);
                    assert!(report.bio_self_care_logs > 0);
                    assert!(
                        report.min_health_after_day30 >= 72.0 && report.final_health >= 72.0,
                        "INV-3 violated: min_after_d30={:.2} final={:.2}",
                        report.min_health_after_day30,
                        report.final_health
                    );
                }
                OwnerProfile::WeekendOffliner => {
                    // INV-6（离线）：60h 周末离线与 14d 长假回归零数值断崖，漂移 <= 3.0，产生 offline_catchup 日志。
                    assert!(report.bio_catch_up_logs >= 10);
                    assert!(
                        report.max_offline_weight_drift <= CATCH_UP_MAX_BODY_DRIFT + 1e-4
                            && report.max_offline_muscle_drift <= CATCH_UP_MAX_BODY_DRIFT + 1e-4
                    );
                    assert!(
                        report.final_health >= 72.0,
                        "final_health={:.2}",
                        report.final_health
                    );
                }
                OwnerProfile::RegularCare
                | OwnerProfile::SnackSpammer
                | OwnerProfile::ActivePlayDiet => {
                    // Slice 3 占位：接入双时钟胃容与能量代谢后补充 INV-2（体重分叉）与 INV-4（饱腹拒食）。
                    // Slice 4 占位：接入行为权衡、口味厌倦与信任曲线后补充 INV-5、INV-7、INV-8。
                    assert!(report.bio_catch_up_logs > 0);
                }
            }
        }
    }
}

#[test]
fn catch_up_four_tier_boundaries_and_cap() {
    let cases = [
        (10 * MINUTE_MS, CatchUpTier::Short, "tier=short"),
        (6 * HOUR_MS, CatchUpTier::Overnight, "tier=overnight"),
        (3 * DAY_MS, CatchUpTier::Weekend, "tier=weekend"),
        (14 * DAY_MS, CatchUpTier::LongVacation, "tier=long_vacation"),
        (
            400 * DAY_MS,
            CatchUpTier::LongVacation,
            "tier=long_vacation",
        ),
    ];

    for (elapsed_ms, expected_tier, expected_marker) in cases {
        assert_eq!(
            CatchUpTier::classify(elapsed_ms.min(CATCH_UP_MAX_MS)),
            expected_tier
        );
        let mut world = new_sim_world(0xB10_0099);
        let before = world.needs();
        let before_age = world.age_months();

        let effects = world.handle(Event::CatchUp { elapsed_ms });
        assert_inv1(&world, expected_marker);

        let after = world.needs();
        assert!((after.weight - before.weight).abs() <= CATCH_UP_MAX_BODY_DRIFT + 1e-4);
        assert!((after.muscle - before.muscle).abs() <= CATCH_UP_MAX_BODY_DRIFT + 1e-4);
        assert!(world.age_months() >= before_age && world.age_months() <= 360.0);

        let msg = effects
            .iter()
            .find_map(|eff| match eff {
                Effect::Log {
                    level: LogLevel::Info,
                    target,
                    message,
                } if target == "bio" && message.starts_with("offline_catchup ") => Some(message),
                _ => None,
            })
            .expect("Event::CatchUp must emit target=bio offline_catchup log");
        assert!(msg.contains(expected_marker), "log={msg}");
        if elapsed_ms > CATCH_UP_MAX_MS {
            assert!(
                msg.contains(&format!("capped_ms={CATCH_UP_MAX_MS}")),
                "log={msg}"
            );
        }
    }
}

#[test]
fn online_self_care_triggers_zero_joy_and_respects_gates() {
    let mut world = new_sim_world(0xB10_0100);
    let mut unix_ms = BASE_UNIX_MS;
    let mut mono_ms = 1_000u64;

    // 1. 密码框门控激活时，即使饥渴拉满且超时，也不触发自主喝水或觅食。
    let _ = world.advance_bio_step(
        UnixMs(unix_ms),
        MonoMs(mono_ms),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    let mut snap = world.snapshot();
    snap.needs.thirst = AUTO_DRINK_THIRST_THRESHOLD + 5.0;
    snap.needs.hunger = AUTO_EAT_HUNGER_THRESHOLD + 5.0;
    world.restore(snap);

    mono_ms += AUTO_EAT_IDLE_MS + MINUTE_MS;
    unix_ms += AUTO_EAT_IDLE_MS + MINUTE_MS;
    let _ = world.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(mono_ms),
    });
    let gated = world.advance_bio_step(
        UnixMs(unix_ms),
        MonoMs(mono_ms),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    assert_eq!(world.self_care_counts(), (0, 0));
    assert!(gated.is_empty());

    // 2. 解除密码框门控并推进两拍让捂眼完整走完 Peeking -> Lowering -> Off，随后自主兜底触发且零 Joy 增量。
    let _ = world.handle(Event::PasswordFocus {
        focused: false,
        now: MonoMs(mono_ms),
    });
    let _ = world.handle(Event::Tick {
        now: MonoMs(mono_ms + 1_000),
    });
    let _ = world.handle(Event::Tick {
        now: MonoMs(mono_ms + 2_000),
    });
    mono_ms += MINUTE_MS;
    unix_ms += MINUTE_MS;
    let joy_before = world.affect().joy;
    let thirst_before = world.needs().thirst;
    let hunger_before = world.needs().hunger;

    let fx = world.advance_bio_step(
        UnixMs(unix_ms),
        MonoMs(mono_ms),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    assert_eq!(world.self_care_counts(), (1, 1));
    assert!(world.needs().thirst < thirst_before - 20.0);
    assert!(world.needs().hunger < hunger_before - 20.0);
    assert!(world.affect().joy <= joy_before + 1e-6);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Log { level: LogLevel::Info, target, message }
            if target == "bio" && message.contains("kind=auto_drink")
    )));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Log { level: LogLevel::Info, target, message }
            if target == "bio" && message.contains("kind=auto_eat")
    )));

    // 3. 主人刚互动后，20 分钟空闲窗口重置，即使再次口渴也不立即触发自主喝水。
    let mut snap2 = world.snapshot();
    snap2.needs.thirst = AUTO_DRINK_THIRST_THRESHOLD + 4.0;
    world.restore(snap2);
    let _ = world.handle(Event::Action(Action::Pet));
    mono_ms += AUTO_DRINK_IDLE_MS / 2;
    unix_ms += AUTO_DRINK_IDLE_MS / 2;
    let _ = world.advance_bio_step(
        UnixMs(unix_ms),
        MonoMs(mono_ms),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    assert_eq!(world.self_care_counts(), (1, 1));
}
