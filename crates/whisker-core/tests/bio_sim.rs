//! 5-Profile 90 天确定性无头生物仿真（`bio_sim`），验证 Phase 1 胃容/代谢/社交电量全链路与双挡核心不变式。

use whisker_core::{
    behavior::{ActionWeights, Behavior, capability_weight_multiplier},
    effect::Effect,
    event::{Event, TreatKind, WeatherKind},
    geom::{Point, Rect},
    logging::LogLevel,
    stats::{Action, Breed, GrowthPace, Sex},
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
const BASE_UNIX_MS: u64 = 1_767_225_600_000;
const TZ_SHANGHAI_OFFSET_SECS: i32 = 8 * 3600;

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
    weight: f32,
    auto_drink: u32,
    auto_eat: u32,
}

#[derive(Debug, Default)]
struct SimReport {
    checkpoints: Vec<Checkpoint>,
    bio_self_care_logs: usize,
    bio_catch_up_logs: usize,
    bio_feed_logs: usize,
    feed_refusals: u32,
    treat_satiations: u32,
    max_offline_weight_drift: f32,
    max_offline_muscle_drift: f32,
    start_weight: f32,
    final_weight: f32,
    final_muscle: f32,
    final_health: f32,
    min_health_after_day30: f32,
    effective_age_months: f32,
}

impl SimReport {
    fn checkpoint(&self, day: u32) -> Checkpoint {
        *self
            .checkpoints
            .iter()
            .find(|c| c.day == day)
            .expect("missing checkpoint day")
    }
}

struct SimClock {
    unix_ms: u64,
    mono_ms: u64,
}

fn new_sim_world(seed: u64) -> World {
    let mut world = World::new(
        Point::new(200, 752),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1040),
        seed,
    );
    // 统一默认成年猫基线（对齐 BIO_RESONANCE_TEST_PLAN §1.1：24 月龄、体脂 30、肌肉 35）。
    let mut snap = world.snapshot();
    snap.age_months = 24.0;
    snap.breed = Breed::OrangeTabby;
    snap.sex = Sex::Male;
    snap.needs.weight = 30.0;
    snap.needs.muscle = 35.0;
    world.restore(snap);
    world
}

fn has_bio_log(fx: &[Effect], needle: &str) -> bool {
    fx.iter().any(|e| {
        matches!(e, Effect::Log { level: LogLevel::Info, target, message }
            if target == "bio" && message.contains(needle))
    })
}

fn assert_inv1(world: &World, ctx: &str) {
    let n = world.needs();
    let vals = [
        n.hunger,
        n.thirst,
        n.fatigue,
        n.weight,
        n.happiness,
        n.health,
        n.muscle,
    ];
    assert!(
        vals.iter()
            .all(|v| v.is_finite() && (0.0..=100.0).contains(v)),
        "{ctx}: INV-1 needs out of range: {n:?}"
    );
    let a = world.affect();
    assert!(
        [a.joy, a.fear, a.anger]
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            && a.joy + a.fear.max(a.anger) <= 1.0 + 1e-5,
        "{ctx}: INV-1 affect violated: {a:?}"
    );
    let age = world.age_months();
    assert!(age.is_finite() && (0.0..=360.0).contains(&age));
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
            } else if message.starts_with("feed ") {
                report.bio_feed_logs += 1;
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
            let act_fx = world.handle(Event::Action(act));
            count_bio_logs(&act_fx, report);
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
    let n = world.needs();
    if day >= 30 {
        report.min_health_after_day30 = report.min_health_after_day30.min(n.health);
    }
    if CHECKPOINT_DAYS.contains(&day) {
        let (auto_drink, auto_eat) = world.self_care_counts();
        report.checkpoints.push(Checkpoint {
            day,
            weight: n.weight,
            auto_drink,
            auto_eat,
        });
    }
}

fn run_profile(profile: OwnerProfile, pace: GrowthPace) -> SimReport {
    let mut world = new_sim_world(profile.seed());
    world.set_growth_pace(pace);
    let start_age = world.age_months();
    let mut clk = SimClock {
        unix_ms: BASE_UNIX_MS,
        mono_ms: 1_000,
    };
    let mut report = SimReport {
        start_weight: world.needs().weight,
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
            OwnerProfile::RegularCare => run_online_day(
                &mut world,
                &mut clk,
                14 * 60,
                10 * HOUR_MS,
                &mut report,
                "RegularCare/overnight",
                |m| match m {
                    60 | 360 | 660 => Some(Action::Eat),
                    120 | 420 | 720 => Some(Action::Drink),
                    240 => Some(Action::Snack),
                    480 => Some(Action::Play),
                    180 | 780 => Some(Action::Pet),
                    _ => None,
                },
            ),
            OwnerProfile::SnackSpammer => run_online_day(
                &mut world,
                &mut clk,
                12 * 60,
                12 * HOUR_MS,
                &mut report,
                "SnackSpammer/overnight",
                |m| match m {
                    60 | 240 | 540 | 542 | 544 => Some(Action::Eat),
                    120 | 480 => Some(Action::Drink),
                    180 | 300 | 420 | 550 | 552 | 554 | 556 => Some(Action::Snack),
                    _ => None,
                },
            ),
            OwnerProfile::ActivePlayDiet => run_online_day(
                &mut world,
                &mut clk,
                14 * 60,
                10 * HOUR_MS,
                &mut report,
                "ActivePlayDiet/overnight",
                |m| match m {
                    60 => Some(Action::Eat),
                    540 if day.is_multiple_of(2) => Some(Action::Eat),
                    120 | 480 | 720 => Some(Action::Drink),
                    180 | 420 | 660 => Some(Action::Play),
                    _ => None,
                },
            ),
            OwnerProfile::BusyWorker => run_online_day(
                &mut world,
                &mut clk,
                12 * 60,
                12 * HOUR_MS,
                &mut report,
                "BusyWorker/overnight",
                |_| None,
            ),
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

    let (refusals, satiations, _) = world.bio_counters();
    report.feed_refusals = refusals;
    report.treat_satiations = satiations;
    report.effective_age_months =
        (start_age + (world.age_months() - start_age) * pace.multiplier()).min(360.0);
    let final_n = world.needs();
    report.final_weight = final_n.weight;
    report.final_muscle = final_n.muscle;
    report.final_health = final_n.health;
    report
}

fn run_suite_for_pace(pace: GrowthPace) -> [SimReport; 5] {
    std::thread::scope(|scope| {
        let handles: Vec<_> = OwnerProfile::ALL
            .into_iter()
            .map(|p| scope.spawn(move || run_profile(p, pace)))
            .collect();
        let mut iter = handles.into_iter().map(|h| h.join().expect("sim panicked"));
        [
            iter.next().unwrap(),
            iter.next().unwrap(),
            iter.next().unwrap(),
            iter.next().unwrap(),
            iter.next().unwrap(),
        ]
    })
}

fn assert_pace_suite(reports: &[SimReport; 5], pace: GrowthPace) {
    let [regular, snack, active, busy, weekend] = reports;
    for (idx, profile) in OwnerProfile::ALL.into_iter().enumerate() {
        let r = &reports[idx];
        assert_eq!(
            r.checkpoints.len(),
            CHECKPOINT_DAYS.len(),
            "{}",
            profile.name()
        );
        assert!(r.effective_age_months.is_finite() && r.effective_age_months <= 360.0);
        assert!(r.bio_catch_up_logs > 0, "{}", profile.name());
    }

    // INV-2：体成分方向性（SnackSpammer > RegularCare > ActivePlayDiet；ActivePlayDiet 肌肉 > SnackSpammer）。
    let d3_gain = snack.checkpoint(3).weight - snack.start_weight;
    if pace == GrowthPace::Standard {
        assert!(d3_gain >= 5.0, "Pet5x Day3 gain too small: {d3_gain:.2}");
    } else {
        assert!(
            d3_gain > 0.5,
            "Realistic1x Day3 gain too small: {d3_gain:.2}"
        );
    }
    assert!(
        snack.final_weight > regular.final_weight + 5.0
            && regular.final_weight > active.final_weight + 5.0,
        "{pace:?}: weight ordering failed (snack={:.2}, regular={:.2}, active={:.2})",
        snack.final_weight,
        regular.final_weight,
        active.final_weight
    );
    assert!(
        active.final_muscle > snack.final_muscle + 5.0,
        "{pace:?}: muscle ordering failed (active={:.2}, snack={:.2})",
        active.final_muscle,
        snack.final_muscle
    );

    // INV-4：饱腹拒食与零食犯腻门控生效并写 target="bio" 审计日志。
    assert!(snack.feed_refusals > 0 && snack.treat_satiations > 0 && snack.bio_feed_logs > 0);

    // INV-3：BusyWorker 30/90 天自主生活兜底生效且 health >= 72.0。
    let cp30 = busy.checkpoint(30);
    let cp90 = busy.checkpoint(90);
    assert!(cp30.auto_drink > 0 && cp30.auto_eat > 0);
    assert!(cp90.auto_drink > cp30.auto_drink && cp90.auto_eat > cp30.auto_eat);
    assert!(busy.bio_self_care_logs > 0);
    assert!(
        busy.min_health_after_day30 >= 72.0 && busy.final_health >= 72.0,
        "{pace:?}: busy min_h={:.2} final_h={:.2} final_w={:.2} final_m={:.2}",
        busy.min_health_after_day30,
        busy.final_health,
        busy.final_weight,
        busy.final_muscle
    );

    // INV-6（离线）：60h 周末与 14d 长假漂移 <= 3.0。
    assert!(weekend.bio_catch_up_logs >= 10 && weekend.final_health >= 72.0);
    assert!(
        weekend.max_offline_weight_drift <= CATCH_UP_MAX_BODY_DRIFT + 1e-4
            && weekend.max_offline_muscle_drift <= CATCH_UP_MAX_BODY_DRIFT + 1e-4
    );
}

#[test]
fn five_profiles_90d_dual_pace_invariants() {
    let (pet5x, real1x) = std::thread::scope(|scope| {
        let h5 = scope.spawn(|| run_suite_for_pace(GrowthPace::Standard));
        let h1 = scope.spawn(|| run_suite_for_pace(GrowthPace::Slow));
        (h5.join().unwrap(), h1.join().unwrap())
    });

    assert_pace_suite(&pet5x, GrowthPace::Standard);
    assert_pace_suite(&real1x, GrowthPace::Slow);

    let gain5_d3 = pet5x[1].checkpoint(3).weight - pet5x[1].start_weight;
    let gain1_d3 = real1x[1].checkpoint(3).weight - real1x[1].start_weight;
    assert!(
        gain5_d3 > gain1_d3 * 2.0,
        "Pet5x 应显著快于 Realistic1x：gain5_d3={gain5_d3:.2} gain1_d3={gain1_d3:.2}"
    );
}

#[test]
fn phase1_stomach_refusal_treat_satiation_and_social_hysteresis() {
    let mut world = new_sim_world(0xB10_0200);
    world.handle(Event::Tick { now: MonoMs(1_000) });

    // 1. 连续喂主食触发胃容拒食（零热量/零开心/零 Joy + target="bio" 日志）。
    let _ = world.handle(Event::Action(Action::Eat));
    assert!(world.stomach().stomach_fullness >= 0.80);
    let (k0, h0, j0) = (
        world.stomach().stomach_kcal,
        world.needs().happiness,
        world.affect().joy,
    );
    let refuse_fx = world.handle(Event::Action(Action::Eat));
    assert_eq!(
        (
            world.stomach().stomach_kcal,
            world.needs().happiness,
            world.affect().joy
        ),
        (k0, h0, j0)
    );
    assert!(has_bio_log(&refuse_fx, "outcome=refused_full"));

    // 2. 连续喂猫条：前 3 根通过且犯腻递减，第 4 根拒食（零热量/零 Joy）。
    let mut w_treat = new_sim_world(0xB10_0201);
    w_treat.handle(Event::Tick { now: MonoMs(1_000) });
    for i in 0..3 {
        let _ = w_treat.handle(Event::FeedTreat(TreatKind::Tube));
        assert!(w_treat.treat_active());
        w_treat.handle(Event::Tick {
            now: MonoMs(2_000 + i * 5_000),
        });
    }
    let (k4, j4) = (w_treat.stomach().stomach_kcal, w_treat.affect().joy);
    let fx4 = w_treat.handle(Event::FeedTreat(TreatKind::Tube));
    assert_eq!(
        (w_treat.stomach().stomach_kcal, w_treat.affect().joy),
        (k4, j4)
    );
    assert!(has_bio_log(&fx4, "outcome=refused_satiated"));

    // 3. 连续抚摸触发社交电量过刺激（<= 0.20），静置 1m 仍在迟滞区不解除，再 3m 恢复 >= 0.55 解除。
    let mut w_soc = new_sim_world(0xB10_0202);
    let mut t = 1_000u64;
    w_soc.handle(Event::Tick { now: MonoMs(t) });
    let mut saw_enter = false;
    for _ in 0..35 {
        t += 100;
        if has_bio_log(
            &w_soc.handle(Event::Action(Action::Pet)),
            "overstimulated_enter",
        ) {
            saw_enter = true;
            break;
        }
    }
    assert!(saw_enter && w_soc.social_battery().overstimulated);
    let cap_over = w_soc.capability_view();
    assert!(
        capability_weight_multiplier(&cap_over, Behavior::Groom)
            > capability_weight_multiplier(&cap_over, Behavior::Nuzzle)
    );

    t += MINUTE_MS;
    let _ = w_soc.advance_bio_step(
        UnixMs(BASE_UNIX_MS + MINUTE_MS),
        MonoMs(t),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    assert!(w_soc.social_battery().overstimulated);

    t += 3 * MINUTE_MS;
    let rec_fx = w_soc.advance_bio_step(
        UnixMs(BASE_UNIX_MS + 4 * MINUTE_MS),
        MonoMs(t),
        3 * MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    assert!(!w_soc.social_battery().overstimulated && has_bio_log(&rec_fx, "overstimulated_exit"));

    let _ = w_soc.handle(Event::Weather(WeatherKind::Rain));
    let rain_w = whisker_core::behavior::apply_capability_to_action_weights(
        ActionWeights::DEV_FIXED,
        &w_soc.capability_view(),
    );
    assert!(rain_w.walk < ActionWeights::DEV_FIXED.walk && rain_w.walk.is_finite());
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
        let (before, before_age) = (world.needs(), world.age_months());
        let effects = world.handle(Event::CatchUp { elapsed_ms });
        assert_inv1(&world, expected_marker);
        let after = world.needs();
        assert!((after.weight - before.weight).abs() <= CATCH_UP_MAX_BODY_DRIFT + 1e-4);
        assert!((after.muscle - before.muscle).abs() <= CATCH_UP_MAX_BODY_DRIFT + 1e-4);
        assert!(world.age_months() >= before_age && world.age_months() <= 360.0);
        assert!(has_bio_log(&effects, expected_marker));
        if elapsed_ms > CATCH_UP_MAX_MS {
            assert!(has_bio_log(
                &effects,
                &format!("capped_ms={CATCH_UP_MAX_MS}")
            ));
        }
    }
}

#[test]
fn online_self_care_triggers_zero_joy_and_respects_gates() {
    let mut world = new_sim_world(0xB10_0100);
    let (mut unix_ms, mut mono_ms) = (BASE_UNIX_MS, 1_000u64);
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
    assert!(
        world
            .advance_bio_step(
                UnixMs(unix_ms),
                MonoMs(mono_ms),
                MINUTE_MS,
                TZ_SHANGHAI_OFFSET_SECS
            )
            .is_empty()
    );
    assert_eq!(world.self_care_counts(), (0, 0));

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
    let (j0, t0, h0) = (
        world.affect().joy,
        world.needs().thirst,
        world.needs().hunger,
    );
    let fx = world.advance_bio_step(
        UnixMs(unix_ms),
        MonoMs(mono_ms),
        MINUTE_MS,
        TZ_SHANGHAI_OFFSET_SECS,
    );
    assert_eq!(world.self_care_counts(), (1, 1));
    assert!(world.needs().thirst < t0 - 20.0 && world.needs().hunger < h0 - 20.0);
    assert!(world.affect().joy <= j0 + 1e-6);
    assert!(has_bio_log(&fx, "kind=auto_drink") && has_bio_log(&fx, "kind=auto_eat"));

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
