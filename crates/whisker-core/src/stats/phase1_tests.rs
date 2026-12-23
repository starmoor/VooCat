//! 生物共振 Phase 1 专项单元测试：覆盖胃门控、犯腻衰减、能量死区、非对称代谢、24h 上限、社交迟滞与 L4 能力视图。

use crate::affect::{Affect, AffectChannel};
use crate::event::WeatherKind;

use super::*;

const HOUR_MS: u64 = 3_600_000;
const MIN_MS: u64 = 60_000;

#[test]
fn bio_tuning_presets_and_sanitize_enforce_safe_bounds() {
    let std = BioTuning::default();
    assert!((std.growth_pace - 5.0).abs() < 1e-6);
    assert!((std.kcal_per_fat_gain - 18.0).abs() < 1e-6);
    assert!((std.kcal_per_fat_burn - 24.0).abs() < 1e-6);
    assert!((std.kcal_per_muscle_gain - 12.0).abs() < 1e-6);
    assert!((std.energy_deadband_kcal - 25.0).abs() < 1e-6);
    assert_eq!(std.daily_fat_delta_bounds(), (-5.0, 7.5));
    assert!((std.meal_refuse_fullness - 0.80).abs() < 1e-6);
    assert!((std.water_refuse_fullness - 0.95).abs() < 1e-6);
    assert!((std.social_enter_fatigue - 0.20).abs() < 1e-6);
    assert!((std.social_exit_fatigue - 0.55).abs() < 1e-6);

    let real = BioTuning::realistic_1x();
    assert!((real.growth_pace - 1.0).abs() < 1e-6);
    assert!((real.kcal_per_fat_gain - 90.0).abs() < 1e-6);
    assert!((real.kcal_per_fat_burn - 120.0).abs() < 1e-6);
    assert!((real.kcal_per_muscle_gain - 60.0).abs() < 1e-6);
    assert_eq!(real.daily_fat_delta_bounds(), (-2.5, 3.5));

    for pace in GrowthPace::ALL {
        assert_eq!(GrowthPace::parse(pace.as_str()), Some(pace));
        assert_eq!(GrowthPace::parse(pace.label()), Some(pace));
        let by_pace = BioTuning::from_pace(pace);
        assert!((by_pace.growth_pace - pace.multiplier()).abs() < 1e-6);
    }
    assert_eq!(GrowthPace::parse("turbo"), None);

    let mut shifted = BioTuning::standard_5x();
    shifted.set_growth_pace(1.0);
    assert_eq!(shifted, real);

    let mut dirty = BioTuning {
        growth_pace: f32::NAN,
        kcal_per_fat_gain: 0.0,
        kcal_per_fat_burn: -10.0,
        kcal_per_muscle_gain: f32::INFINITY,
        energy_deadband_kcal: 999.0,
        energy_balance_limit_kcal: -50.0,
        meal_refuse_fullness: 0.50,
        meal_partial_fullness: 0.90,
        social_enter_fatigue: 0.70,
        social_exit_fatigue: 0.40,
        ..BioTuning::default()
    };
    dirty.sanitize();
    assert!(dirty.growth_pace.is_finite() && dirty.growth_pace >= 0.25);
    assert!(dirty.kcal_per_fat_gain >= 1.0);
    assert!(dirty.kcal_per_fat_burn >= 1.0);
    assert!(dirty.kcal_per_muscle_gain >= 1.0);
    assert!(dirty.energy_deadband_kcal <= dirty.energy_balance_limit_kcal);
    assert!(dirty.meal_partial_fullness <= dirty.meal_refuse_fullness);
    assert!(dirty.social_exit_fatigue > dirty.social_enter_fatigue);
}

#[test]
fn stomach_meal_and_water_gating_block_overfeeding() {
    let tuning = BioTuning::default();
    let taste = TasteProfile::default();
    let mut stomach = StomachState::default();

    // 空胃喂主食：正常吃下 110 kcal 与 0.55 充盈。
    let first = stomach.feed_kind(FoodKind::Meal, 60.0, &taste, &tuning);
    assert_eq!(first.outcome, FeedOutcome::Eaten);
    assert!((first.kcal_added - 110.0).abs() < 1e-4);
    assert!((first.fullness_added - 0.55).abs() < 1e-4);
    assert!((first.joy_scale - 1.0).abs() < 1e-4);
    assert!((first.health_delta - 1.0).abs() < 1e-4);

    // 0.55 充盈再喂主食：半饱减半进食（55 kcal，0.4× 情绪，微撑健康 -0.3）。
    let second = stomach.feed_kind(FoodKind::Meal, 45.0, &taste, &tuning);
    assert_eq!(second.outcome, FeedOutcome::Partial);
    assert!((second.kcal_added - 55.0).abs() < 1e-4);
    assert!((second.fullness_added - 0.275).abs() < 1e-4);
    assert!((second.joy_scale - 0.4).abs() < 1e-4);
    assert!((second.health_delta + 0.3).abs() < 1e-4);
    assert!(stomach.stomach_fullness >= 0.80);

    // 充盈 >= 0.80 再喂主食：严格拒食，零热量、零情绪收益。
    let before_kcal = stomach.stomach_kcal;
    let third = stomach.feed_kind(FoodKind::Meal, 50.0, &taste, &tuning);
    assert_eq!(third.outcome, FeedOutcome::RefusedFull);
    assert!(!third.outcome.is_accepted());
    assert_eq!(third.kcal_added, 0.0);
    assert_eq!(third.joy_scale, 0.0);
    assert_eq!(third.immediate_hunger_delta, 0.0);
    assert_eq!(stomach.stomach_kcal, before_kcal);

    // 清水仅 >= 0.95 暂缓：0.825 时仍允许喝水，0.95 时暂缓。
    let water_ok = stomach.feed_kind(FoodKind::Water, 50.0, &taste, &tuning);
    assert_eq!(water_ok.outcome, FeedOutcome::Eaten);
    assert_eq!(water_ok.kcal_added, 0.0);
    assert!((water_ok.thirst_delta + 55.0).abs() < 1e-4);

    stomach.stomach_fullness = 0.95;
    let water_refused = stomach.feed_kind(FoodKind::Water, 50.0, &taste, &tuning);
    assert_eq!(water_refused.outcome, FeedOutcome::RefusedFull);
    assert_eq!(water_refused.thirst_delta, 0.0);
    assert_eq!(water_refused.joy_scale, 0.0);

    // 不饿（hunger < 12）即使空胃也拒吃主食。
    let mut empty = StomachState::default();
    let not_hungry = empty.feed_kind(FoodKind::Meal, 10.0, &taste, &tuning);
    assert_eq!(not_hungry.outcome, FeedOutcome::RefusedFull);
    assert_eq!(not_hungry.kcal_added, 0.0);
    assert_eq!(not_hungry.joy_scale, 0.0);
}

#[test]
fn stomach_treat_penetration_decay_and_fourth_tube_refusal() {
    let tuning = BioTuning::default();
    let taste = TasteProfile::default();

    // 连续喂 4 条猫条：第 1 条 1.00×、第 2 条 ~0.54×、第 3 条 <= 0.25×、第 4 条拒吃。
    let mut stomach = StomachState::default();
    let r1 = stomach.feed_kind(FoodKind::TreatTube, 30.0, &taste, &tuning);
    let r2 = stomach.feed_kind(FoodKind::TreatTube, 30.0, &taste, &tuning);
    let r3 = stomach.feed_kind(FoodKind::TreatTube, 30.0, &taste, &tuning);
    let r4 = stomach.feed_kind(FoodKind::TreatTube, 30.0, &taste, &tuning);

    assert_eq!(r1.outcome, FeedOutcome::Eaten);
    assert_eq!(r2.outcome, FeedOutcome::Eaten);
    assert_eq!(r3.outcome, FeedOutcome::Eaten);
    assert_eq!(r4.outcome, FeedOutcome::RefusedSatiated);

    assert!((r1.joy_scale - 1.0).abs() < 1e-4);
    assert!((r2.joy_scale - 0.68_f32.powf(1.6)).abs() < 1e-4);
    assert!((r3.joy_scale - 0.36_f32.powf(1.6)).abs() < 1e-4);
    assert!(
        r3.joy_scale <= 0.25,
        "第 3 条猫条收益应 <= 0.25: {}",
        r3.joy_scale
    );
    assert_eq!(r4.kcal_added, 0.0);
    assert_eq!(r4.joy_scale, 0.0);
    assert!((stomach.stomach_kcal - 96.0).abs() < 1e-4);

    // 即使先天最爱猫条（TASTE_MAX = 1.15），第 3 条仍 <= 0.25，第 4 条仍拒吃。
    let mut max_taste_stomach = StomachState::default();
    let tube = FoodKind::TreatTube.spec();
    let _ = max_taste_stomach.feed(tube, 30.0, TASTE_MAX, &tuning);
    let _ = max_taste_stomach.feed(tube, 30.0, TASTE_MAX, &tuning);
    let max_r3 = max_taste_stomach.feed(tube, 30.0, TASTE_MAX, &tuning);
    let max_r4 = max_taste_stomach.feed(tube, 30.0, TASTE_MAX, &tuning);
    assert!(
        max_r3.joy_scale <= 0.25,
        "max taste r3={}",
        max_r3.joy_scale
    );
    assert_eq!(max_r4.outcome, FeedOutcome::RefusedSatiated);

    // 主食拒食（fullness = 0.80）时零食可馋嘴穿透，满至 >= 0.94 时同样拒吃。
    let mut full_stomach = StomachState::new(0.80, 150.0, 0.0);
    assert_eq!(
        full_stomach
            .feed_kind(FoodKind::Meal, 50.0, &taste, &tuning)
            .outcome,
        FeedOutcome::RefusedFull
    );
    let fish = full_stomach.feed_kind(FoodKind::TreatFish, 50.0, &taste, &tuning);
    assert_eq!(fish.outcome, FeedOutcome::Eaten);
    assert!((fish.kcal_added - 38.0).abs() < 1e-4);
    assert!(full_stomach.stomach_fullness >= 0.94);
    let fish_blocked = full_stomach.feed_kind(FoodKind::TreatFish, 50.0, &taste, &tuning);
    assert_eq!(fish_blocked.outcome, FeedOutcome::RefusedSatiated);
    assert_eq!(fish_blocked.kcal_added, 0.0);
}

#[test]
fn stomach_digestion_conserves_energy_and_hunger_relief() {
    let tuning = BioTuning::default();
    let taste = TasteProfile::default();
    let mut stomach = StomachState::default();
    let meal = stomach.feed_kind(FoodKind::Meal, 70.0, &taste, &tuning);
    let mut total_kcal = 0.0_f32;
    let mut total_hunger_delta = meal.immediate_hunger_delta;

    // 睡眠排空慢于清醒排空。
    let mut awake_copy = stomach.clone();
    let mut sleep_copy = stomach.clone();
    let awake_1h = awake_copy.digest(BodyState::Awake, HOUR_MS, &tuning);
    let sleep_1h = sleep_copy.digest(BodyState::Sleeping, HOUR_MS, &tuning);
    assert!(awake_1h.drained_fullness > sleep_1h.drained_fullness);
    assert!(awake_1h.drained_kcal > sleep_1h.drained_kcal);

    // 完整排空 3 小时：110 kcal 全部流出，总饥饿缓解守恒为 -45.0。
    for _ in 0..3 {
        let step = stomach.digest(BodyState::Awake, HOUR_MS, &tuning);
        total_kcal += step.drained_kcal;
        total_hunger_delta += step.hunger_delta;
    }
    assert_eq!(stomach.stomach_fullness, 0.0);
    assert_eq!(stomach.stomach_kcal, 0.0);
    assert!((total_kcal - 110.0).abs() < 1e-4);
    assert!((total_hunger_delta + 45.0).abs() < 1e-4);

    // 犯腻度约 4.5h 消退，并清理近期进食计数。
    let _ = stomach.feed_kind(FoodKind::TreatTube, 50.0, &taste, &tuning);
    assert!(stomach.treat_satiation > 0.30);
    assert!(!stomach.recent_food_counts.is_empty());
    let _ = stomach.digest(BodyState::Awake, 5 * HOUR_MS, &tuning);
    assert_eq!(stomach.treat_satiation, 0.0);
    assert!(stomach.recent_food_counts.is_empty());

    // 脏数据清洗。
    let mut dirty = StomachState {
        stomach_fullness: f32::NAN,
        stomach_kcal: f32::INFINITY,
        treat_satiation: -2.0,
        recent_food_counts: Default::default(),
    };
    dirty.sanitize();
    assert_eq!(dirty.stomach_fullness, 0.0);
    assert_eq!(dirty.stomach_kcal, 0.0);
    assert_eq!(dirty.treat_satiation, 0.0);
}

#[test]
fn metabolic_bmr_and_energy_deadband_strict_zero() {
    let tuning = BioTuning::default();
    assert!((lean_factor(35.0) - 0.9995).abs() < 1e-4);
    assert!((lean_factor(100.0) - 1.37).abs() < 1e-4);
    assert!((age_bmr_factor(2.0) - 1.35).abs() < 1e-5);
    assert!((age_bmr_factor(12.0) - 1.08).abs() < 1e-5);
    assert!((age_bmr_factor(84.0) - 0.98).abs() < 1e-5);
    assert!((age_bmr_factor(240.0) - 0.80).abs() < 1e-5);

    let intact = CatProfile::default();
    let neutered = CatProfile {
        metabolic_state: MetabolicState::Neutered,
        ..CatProfile::default()
    };
    let bmr_intact = bmr_per_hour(&intact, 35.0, &tuning);
    let bmr_neutered = bmr_per_hour(&neutered, 35.0, &tuning);
    assert!((bmr_neutered / bmr_intact - 0.82).abs() < 1e-4);
    assert!(bmr_per_hour(&intact, 80.0, &tuning) > bmr_intact);
    assert!((steps_burn_kcal(100, &tuning) - 0.8).abs() < 1e-5);

    // ±25 kcal 死区内 body_fat 变化严格为 0.0。
    for eb in [-25.0_f32, -12.5, 0.0, 12.5, 25.0] {
        let mut tracker = MetabolicTracker::new(eb, MetabolicSolver::Scalar, &tuning);
        let out = tracker.step_with_flows(40.0, 35.0, 0.0, 0.0, 6 * HOUR_MS, &tuning);
        assert_eq!(out.body_fat_delta, 0.0, "deadband eb={eb}");
        assert_eq!(out.muscle_delta, 0.0, "deadband eb={eb}");
        assert_eq!(out.health_delta, 0.0, "deadband eb={eb}");
        assert_eq!(out.converted_kcal, 0.0, "deadband eb={eb}");
        assert!((tracker.energy_balance - eb).abs() < 1e-5);
    }
}

#[test]
fn metabolic_asymmetric_conversion_rates_match_spec_in_5x_and_1x() {
    let t5 = BioTuning::standard_5x();
    let t1 = BioTuning::realistic_1x();

    // 5.0× 无运动盈余：溢出 100 kcal × 6%/h = 6 kcal -> +6/18 body_fat。
    let mut gain_5x = MetabolicTracker::new(125.0, MetabolicSolver::Scalar, &t5);
    let g5 = gain_5x.step_with_flows(30.0, 35.0, 0.0, 0.0, HOUR_MS, &t5);
    assert!((g5.converted_kcal - 6.0).abs() < 1e-4);
    assert!((g5.body_fat_delta - (6.0 / 18.0)).abs() < 1e-4);
    assert_eq!(g5.muscle_delta, 0.0);

    // 5.0× 活跃运动达标（>= 25 kcal）：25% 转肌肉（12 kcal/muscle），75% 转体脂（18 kcal/fat）。
    let mut mus_5x = MetabolicTracker::new(125.0, MetabolicSolver::Scalar, &t5);
    mus_5x.record_active_kcal(30.0);
    let m5 = mus_5x.step_with_flows(30.0, 35.0, 0.0, 0.0, HOUR_MS, &t5);
    assert!((m5.muscle_delta - (1.5 / 12.0)).abs() < 1e-4);
    assert!((m5.body_fat_delta - (4.5 / 18.0)).abs() < 1e-4);
    assert!((m5.converted_kcal - 6.0).abs() < 1e-4);

    // 5.0× 赤字燃脂：溢出 100 kcal × 6%/h = 6 kcal -> -6/24 body_fat（易胖难瘦 0.75× 效率）。
    let mut burn_5x = MetabolicTracker::new(-125.0, MetabolicSolver::Scalar, &t5);
    let b5 = burn_5x.step_with_flows(50.0, 35.0, 0.0, 0.0, HOUR_MS, &t5);
    assert!((b5.converted_kcal - 6.0).abs() < 1e-4);
    assert!((b5.body_fat_delta + (6.0 / 24.0)).abs() < 1e-4);
    assert_eq!(b5.muscle_delta, 0.0);
    assert!(b5.body_fat_delta.abs() < g5.body_fat_delta);

    // 低体脂（< 15.0）赤字折损 50% 肌肉并微拖健康。
    let mut low_fat = MetabolicTracker::new(-125.0, MetabolicSolver::Scalar, &t5);
    let lf = low_fat.step_with_flows(12.0, 40.0, 0.0, 0.0, HOUR_MS, &t5);
    assert!((lf.body_fat_delta + (3.0 / 24.0)).abs() < 1e-4);
    assert!((lf.muscle_delta + (3.0 / 12.0)).abs() < 1e-4);
    assert!(lf.health_delta < 0.0);

    // 1.0× 写实档同条件精确缩放（90 / 120 / 60）。
    let mut gain_1x = MetabolicTracker::new(125.0, MetabolicSolver::Scalar, &t1);
    let g1 = gain_1x.step_with_flows(30.0, 35.0, 0.0, 0.0, HOUR_MS, &t1);
    assert!((g1.body_fat_delta - (6.0 / 90.0)).abs() < 1e-4);

    let mut mus_1x = MetabolicTracker::new(125.0, MetabolicSolver::Scalar, &t1);
    mus_1x.record_active_kcal(30.0);
    let m1 = mus_1x.step_with_flows(30.0, 35.0, 0.0, 0.0, HOUR_MS, &t1);
    assert!((m1.muscle_delta - (1.5 / 60.0)).abs() < 1e-4);
    assert!((m1.body_fat_delta - (4.5 / 90.0)).abs() < 1e-4);

    let mut burn_1x = MetabolicTracker::new(-125.0, MetabolicSolver::Scalar, &t1);
    let b1 = burn_1x.step_with_flows(50.0, 35.0, 0.0, 0.0, HOUR_MS, &t1);
    assert!((b1.body_fat_delta + (6.0 / 120.0)).abs() < 1e-4);

    // 步长无关性：60 × 1 分钟步进与 1 × 1 小时步进误差 < 1e-4。
    let mut minute_tracker = MetabolicTracker::new(125.0, MetabolicSolver::Scalar, &t5);
    let mut sum_fat = 0.0_f32;
    for _ in 0..60 {
        let step = minute_tracker.step_with_flows(30.0 + sum_fat, 35.0, 0.0, 0.0, MIN_MS, &t5);
        sum_fat += step.body_fat_delta;
    }
    assert!((sum_fat - g5.body_fat_delta).abs() < 1e-4);
}

#[test]
fn metabolic_24h_rolling_caps_hold_for_5x_and_1x() {
    for (tuning, expected_loss_cap, expected_gain_cap) in [
        (BioTuning::standard_5x(), 5.0_f32, 7.5_f32),
        (BioTuning::realistic_1x(), 2.5_f32, 3.5_f32),
    ] {
        // 连续 24h 极端盈余：增脂严格封顶。
        let mut gainer = MetabolicTracker::new(300.0, MetabolicSolver::Scalar, &tuning);
        let mut fat = 30.0_f32;
        let mut gain_24h = 0.0_f32;
        for _ in 0..24 {
            let out = gainer.step_with_flows(fat, 35.0, 300.0, 0.0, HOUR_MS, &tuning);
            fat += out.body_fat_delta;
            gain_24h += out.body_fat_delta;
        }
        assert!(
            gain_24h <= expected_gain_cap + 1e-4,
            "gain_24h={gain_24h} cap={expected_gain_cap}"
        );
        assert!(
            (gain_24h - expected_gain_cap).abs() < 1e-3,
            "极端盈余应触达 24h 上限: {gain_24h} vs {expected_gain_cap}"
        );

        // 连续 24h 极端赤字：减脂严格封顶。
        let mut burner = MetabolicTracker::new(-300.0, MetabolicSolver::Scalar, &tuning);
        let mut burn_fat = 80.0_f32;
        let mut loss_24h = 0.0_f32;
        for _ in 0..24 {
            let out = burner.step_with_flows(burn_fat, 35.0, 0.0, 300.0, HOUR_MS, &tuning);
            burn_fat += out.body_fat_delta;
            loss_24h += out.body_fat_delta;
        }
        assert!(
            loss_24h >= -expected_loss_cap - 1e-4,
            "loss_24h={loss_24h} cap=-{expected_loss_cap}"
        );
        assert!(
            (loss_24h + expected_loss_cap).abs() < 1e-3,
            "极端赤字应触达 24h 下限: {loss_24h} vs -{expected_loss_cap}"
        );
    }

    // 连续 48h 任意 24h 滑动窗口都不超 [-5.0, +7.5]。
    let t5 = BioTuning::standard_5x();
    let mut rolling = MetabolicTracker::new(300.0, MetabolicSolver::Scalar, &t5);
    let mut history = Vec::with_capacity(48);
    let mut fat = 20.0_f32;
    for _ in 0..48 {
        let out = rolling.step_with_flows(fat, 35.0, 300.0, 0.0, HOUR_MS, &t5);
        fat += out.body_fat_delta;
        history.push(out.body_fat_delta);
    }
    for win in history.windows(24) {
        let sum: f32 = win.iter().sum();
        assert!(
            (-5.0 - 1e-4..=7.5 + 1e-4).contains(&sum),
            "24h 滑动窗口越界: {sum}"
        );
    }
}

#[test]
fn social_battery_hysteresis_affect_modulation_and_weather() {
    let tuning = BioTuning::default();
    let mut battery = SocialBattery::default();
    assert!(!battery.overstimulated);
    assert!((battery.level - 1.0).abs() < 1e-6);

    // 跌至 0.21 仍未疲劳。
    assert_eq!(battery.apply_drain(0.79, &tuning), SocialTransition::None);
    assert!(!battery.overstimulated);

    // 跌至 0.20 触发进入疲劳态。
    assert_eq!(
        battery.apply_drain(0.01, &tuning),
        SocialTransition::EnteredFatigue
    );
    assert!(battery.overstimulated);
    assert!((battery.level - 0.20).abs() < 1e-5);

    // 恢复至 0.54（+0.34，清醒需 136 秒）：仍保持疲劳态，绝不抖动退出。
    let tr_54 = battery.recover(BodyState::Awake, 136_000, &tuning);
    assert_eq!(tr_54, SocialTransition::None);
    assert!((battery.level - 0.54).abs() < 1e-4);
    assert!(battery.overstimulated, "0.54 时仍应处于疲劳态");

    // 再恢复 4 秒至 0.55：正式解除疲劳态。
    let tr_55 = battery.recover(BodyState::Awake, 4_000, &tuning);
    assert_eq!(tr_55, SocialTransition::Recovered);
    assert!((battery.level - 0.55).abs() < 1e-4);
    assert!(!battery.overstimulated);

    // 睡眠恢复速率为清醒两倍，高软度+高信任抚摸耗电更慢。
    let mut awake_b = SocialBattery::new(0.20, true, &tuning);
    let mut sleep_b = SocialBattery::new(0.20, true, &tuning);
    let _ = awake_b.recover(BodyState::Awake, MIN_MS, &tuning);
    let _ = sleep_b.recover(BodyState::Sleeping, MIN_MS, &tuning);
    assert!((sleep_b.level - awake_b.level - 0.15).abs() < 1e-4);

    assert!(
        SocialBattery::pet_tolerance_factor(90.0, 90.0)
            < SocialBattery::pet_tolerance_factor(15.0, 15.0)
    );

    // 情绪调制倍率。
    let bold_soft = AffectModulation::from_traits(90.0, 85.0);
    let timid_hard = AffectModulation::from_traits(15.0, 15.0);
    assert!(bold_soft.fear_impulse_mult < timid_hard.fear_impulse_mult);
    assert!(bold_soft.fear_half_life_mult < timid_hard.fear_half_life_mult);
    assert!(bold_soft.anger_impulse_mult < timid_hard.anger_impulse_mult);
    assert!(bold_soft.joy_impulse_mult > timid_hard.joy_impulse_mult);
    assert_eq!(bold_soft.scale_impulse(AffectChannel::Joy, f32::NAN), 0.0);

    // 微天气联动因子。
    let rain = WeatherBioModifiers::for_weather(WeatherKind::Rain);
    let snow = WeatherBioModifiers::for_weather(WeatherKind::Snow);
    let clear = WeatherBioModifiers::for_weather(WeatherKind::Clear);
    let leaves = WeatherBioModifiers::for_weather(WeatherKind::Leaves);
    assert_eq!(rain, snow);
    assert!((rain.sleep_pressure_offset - 0.10).abs() < 1e-6);
    assert!((rain.cozy_nest_weight_mult - 1.35).abs() < 1e-6);
    assert!((rain.sunbath_weight_mult - 0.20).abs() < 1e-6);
    assert!((rain.mobility_weight_mult - 0.88).abs() < 1e-6);
    assert!((clear.sunbath_weight_mult - 1.30).abs() < 1e-6);
    assert!((clear.lively_offset - 3.0).abs() < 1e-6);
    assert_eq!(leaves, WeatherBioModifiers::NEUTRAL);
}

#[test]
fn capability_view_is_bounded_and_differentiates_body_composition() {
    let profile = CatProfile::default();
    let calm = Affect::default();
    let social = SocialBattery::default();

    let lean_needs = Needs {
        weight: 20.0,
        muscle: 75.0,
        ..Needs::default()
    };
    let plump_needs = Needs {
        weight: 60.0,
        muscle: 35.0,
        ..Needs::default()
    };
    let obese_needs = Needs {
        weight: 90.0,
        muscle: 25.0,
        ..Needs::default()
    };

    let lean = CapabilityView::derive(
        &lean_needs,
        &profile,
        calm,
        social,
        WeatherKind::Leaves,
        50.0,
    );
    let plump = CapabilityView::derive(
        &plump_needs,
        &profile,
        calm,
        social,
        WeatherKind::Leaves,
        50.0,
    );
    let obese = CapabilityView::derive(
        &obese_needs,
        &profile,
        calm,
        social,
        WeatherKind::Leaves,
        50.0,
    );

    assert!(lean.is_all_finite_and_bounded());
    assert!(plump.is_all_finite_and_bounded());
    assert!(obese.is_all_finite_and_bounded());

    assert_eq!(lean.body_fat_zone, BodyFatZone::LeanAthletic);
    assert_eq!(plump.body_fat_zone, BodyFatZone::PlumpSweetSpot);
    assert_eq!(obese.body_fat_zone, BodyFatZone::HeavyObese);

    // 活泼度与运动能力随精壮 -> 圆润 -> 重度肥胖递减，且不锁死为 0。
    assert!(lean.effective_lively > plump.effective_lively);
    assert!(plump.effective_lively > obese.effective_lively);
    assert!(obese.effective_lively >= 3.0);
    assert!(lean.jump_height_scale > plump.jump_height_scale);
    assert!(plump.jump_height_scale > obese.jump_height_scale);
    assert!(lean.physical_stamina > obese.physical_stamina);
    assert!(obese.landing_heaviness > lean.landing_heaviness);

    // 性格软硬与依赖度在圆润甜点区（fat = 60）达峰，重度肥胖拐点回落。
    assert!(plump.effective_softness > lean.effective_softness);
    assert!(plump.effective_softness > obese.effective_softness);
    assert!(plump.effective_dependency > lean.effective_dependency);
    assert!(plump.effective_dependency > obese.effective_dependency);

    // 微天气联动：阴雨推高睡眠压力 +0.10，晴朗抬高有效活泼度 +3.0。
    let rain_view = CapabilityView::derive(
        &plump_needs,
        &profile,
        calm,
        social,
        WeatherKind::Rain,
        50.0,
    );
    let clear_view = CapabilityView::derive(
        &plump_needs,
        &profile,
        calm,
        social,
        WeatherKind::Clear,
        50.0,
    );
    assert!((rain_view.sleep_pressure - plump.sleep_pressure - 0.10).abs() < 1e-5);
    assert!((clear_view.effective_lively - plump.effective_lively - 3.0).abs() < 1e-5);

    // 非有限脏输入下全部输出仍严格有限且有界。
    let dirty_needs = Needs {
        hunger: f32::NAN,
        thirst: f32::INFINITY,
        fatigue: f32::NEG_INFINITY,
        weight: f32::NAN,
        happiness: f32::INFINITY,
        health: f32::NEG_INFINITY,
        muscle: f32::NAN,
    };
    let dirty_profile = CatProfile {
        age_months: f32::NAN,
        personality: Personality {
            temperament: f32::INFINITY,
            affectionate: f32::NAN,
            curious: f32::NEG_INFINITY,
            boldness: f32::NAN,
        },
        ..CatProfile::default()
    };
    let dirty_affect = Affect {
        joy: f32::NAN,
        fear: f32::INFINITY,
        anger: f32::NEG_INFINITY,
    };
    let dirty_social = SocialBattery {
        level: f32::NAN,
        overstimulated: false,
    };
    let safe_view = CapabilityView::from_input(CapabilityInput {
        needs: &dirty_needs,
        profile: &dirty_profile,
        affect: dirty_affect,
        social: dirty_social,
        weather: WeatherKind::Snow,
        trust: f32::NAN,
    });
    assert!(safe_view.is_all_finite_and_bounded());
}
