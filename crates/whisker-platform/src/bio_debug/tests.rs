//! Phase 2 T6 生理调试面板契约、仅内存 `BioTuning` 校验、计算型指南估算器与 `target = "bio"` 审计格式单元测试。

use super::*;

#[test]
fn tuning_defaults_and_presets_match_phase2_spec() {
    let mut tuning = BioTuning::default();
    assert!(tuning.validate().is_ok());
    assert!(!tuning.is_overridden());
    assert_eq!(tuning.override_banner(), None);
    assert_eq!(
        GrowthPacePreset::from_multiplier(tuning.growth_pace),
        Some(GrowthPacePreset::Standard)
    );
    assert!((tuning.effective_fat_gain_kcal_per_unit() - 18.0).abs() < 1e-4);
    assert!((tuning.effective_fat_burn_kcal_per_unit() - 24.0).abs() < 1e-4);
    assert!((tuning.effective_daily_fat_gain_cap() - 7.5).abs() < 1e-4);
    assert!((tuning.effective_daily_fat_loss_cap() - 5.0).abs() < 1e-4);
    assert!((tuning.effective_trust_daily_cap() - 5.5).abs() < 1e-4);

    let prev = tuning;
    tuning.apply_pace_preset(GrowthPacePreset::Turbo);
    assert!(tuning.is_overridden());
    assert_eq!(tuning.override_banner(), Some(BIO_TUNING_OVERRIDE_BANNER));
    assert_eq!(GrowthPacePreset::Turbo.label(), "20.0×");
    assert_eq!(GrowthPacePreset::Turbo.key(), "turbo_20x");

    let audit = prev
        .build_override_audit(&tuning, "manual_set")
        .expect("override should emit audit entry");
    assert_eq!(
        audit.format_line(),
        "event=debug_tuning_override reason=manual_set growth_pace=5.0->20.0 persisted=false"
    );

    let reset_audit = tuning
        .build_reset_audit("reset_button")
        .expect("reset should emit audit entry");
    assert_eq!(
        reset_audit.format_line(),
        "event=debug_tuning_reset reason=reset_button growth_pace=20.0->5.0 persisted=false"
    );

    tuning.reset_to_default();
    assert!(!tuning.is_overridden());
    assert!(tuning.build_reset_audit("noop").is_none());
}

#[test]
fn tuning_validation_and_sanitization_prevent_div_by_zero_and_nan() {
    let broken = BioTuning {
        growth_pace: 0.0,
        fat_gain_kcal_base: -50.0,
        fat_burn_kcal_base: f32::NAN,
        energy_deadzone_kcal: f32::INFINITY,
        meal_refuse_fullness: 1.5,
        treat_refuse_satiation: -0.2,
        social_battery_drain_per_sec: 0.0,
        trust_daily_cap_override: Some(-1.0),
    };

    let err = broken.validate().expect_err("broken tuning must fail");
    assert_eq!(err.len(), 8);
    assert_eq!(err[0].field, "growth_pace");
    assert_eq!(err[7].field, "trust_daily_cap_override");

    let mut clean = broken;
    clean.sanitize();
    assert!(clean.validate().is_ok());
    assert_eq!(clean.growth_pace, GROWTH_PACE_RANGE.0);
    assert_eq!(clean.fat_gain_kcal_base, FAT_GAIN_KCAL_BASE_RANGE.0);
    assert_eq!(clean.fat_burn_kcal_base, DEFAULT_FAT_BURN_KCAL_BASE);
    assert_eq!(clean.energy_deadzone_kcal, DEFAULT_ENERGY_DEADZONE_KCAL);
    assert_eq!(clean.meal_refuse_fullness, MEAL_REFUSE_FULLNESS_RANGE.1);
    assert_eq!(clean.treat_refuse_satiation, TREAT_REFUSE_SATIATION_RANGE.0);
    assert_eq!(
        clean.social_battery_drain_per_sec,
        SOCIAL_BATTERY_DRAIN_RANGE.0
    );
    assert_eq!(
        clean.trust_daily_cap_override,
        Some(TRUST_DAILY_CAP_OVERRIDE_RANGE.0)
    );
    assert!(clean.effective_fat_gain_kcal_per_unit().is_finite());
    assert!(clean.effective_fat_gain_kcal_per_unit() > 0.0);
    assert!(clean.effective_fat_burn_kcal_per_unit().is_finite());
    assert!(clean.effective_trust_daily_cap() > 0.0);
}

#[test]
fn estimator_matches_phase2_guide_scenarios_and_asymmetric_rates() {
    // 默认 5.0x 节奏：body_fat=30，每天多喂 3 条猫条（96 kcal/天，18 kcal/+1 fat => 5.33/天），
    // 到圆润区 45 需要 ceil(15 / 5.333) = 3 天；到 Chubby 70 需要 ceil(40 / 5.333) = 8 天。
    let input = BioGuideInput {
        body_fat: 30.0,
        trust: 35.0,
        bmr_per_hour: 9.0,
        daily_active_kcal: 0.0,
        ..BioGuideInput::default()
    };
    let est = estimate_bio_guide(&input);
    assert!((est.daily_maintenance_kcal - 216.0).abs() < 1e-3);
    assert!((est.maintenance_meals_per_day - (216.0 / 110.0)).abs() < 1e-3);
    assert_eq!(est.days_to_round_zone, EstimateDays::Days(3));
    assert_eq!(est.days_to_chubby, EstimateDays::Days(8));
    assert_eq!(est.days_to_slim_down, EstimateDays::AlreadyReached);
    // trust 35 -> 78，5.0x 下公式 derived_trust_daily_cap = 5.5 => ceil(43 / 5.5) = 8 天。
    assert_eq!(est.days_to_unlock_belly, EstimateDays::Days(8));

    let lines = est.summary_lines();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].contains("216 kcal"));
    assert!(lines[1].contains("3 天进入圆润区"));
    assert!(lines[3].contains("最快还需 8 天"));

    // 从 Chubby(70) 控食减肥回标准(35)：赤字 75 kcal/天，5.0x 燃脂汇率 24 kcal/-1 fat => 3.125/天，
    // ceil(35 / 3.125) = 12 天（落在 Phase 1 10-14 天标定区间内）。
    let chubby_input = BioGuideInput {
        body_fat: 70.0,
        trust: 78.0,
        ..BioGuideInput::default()
    };
    let chubby_est = estimate_bio_guide(&chubby_input);
    assert_eq!(chubby_est.days_to_round_zone, EstimateDays::AlreadyReached);
    assert_eq!(chubby_est.days_to_chubby, EstimateDays::AlreadyReached);
    assert_eq!(chubby_est.days_to_slim_down, EstimateDays::Days(12));
    assert_eq!(
        chubby_est.days_to_unlock_belly,
        EstimateDays::AlreadyReached
    );

    // 非对称验证：同 96 kcal/天盈余与赤字、同 20 点体脂差，变瘦比变胖更慢。
    let tuning = BioTuning::default();
    let gain_days = estimate_fat_gain_days(30.0, 50.0, 96.0, &tuning)
        .days()
        .expect("gain days");
    let loss_days = estimate_fat_loss_days(50.0, 30.0, 96.0, &tuning)
        .days()
        .expect("loss days");
    assert!(loss_days > gain_days);
}

#[test]
fn estimator_handles_caps_zero_rates_and_trust_override() {
    let mut realistic = BioTuning::default();
    realistic.apply_pace_preset(GrowthPacePreset::Realistic);
    assert!((derived_trust_daily_cap(1.0) - 2.5).abs() < 1e-4);
    // 1.0x 下 trust 35 -> 78: ceil(43 / 2.5) = 18 天。
    assert_eq!(
        estimate_trust_unlock_days(35.0, &realistic),
        EstimateDays::Days(18)
    );

    // 手动覆盖单日信任上限为 5.0：ceil(43 / 5.0) = 9 天。
    let custom_cap = BioTuning {
        trust_daily_cap_override: Some(5.0),
        ..BioTuning::default()
    };
    assert_eq!(
        estimate_trust_unlock_days(35.0, &custom_cap),
        EstimateDays::Days(9)
    );

    // 极端盈余触发 24h 增脂上限 7.5/天：30 -> 60 (30 点) 至少需要 ceil(30 / 7.5) = 4 天。
    assert_eq!(
        estimate_fat_gain_days(30.0, 60.0, 10_000.0, &BioTuning::default()),
        EstimateDays::Days(4)
    );

    // 零盈余与零赤字返回 Unreachable，非有限输入安全兜底不崩。
    assert_eq!(
        estimate_fat_gain_days(30.0, 45.0, 0.0, &BioTuning::default()),
        EstimateDays::Unreachable
    );
    assert_eq!(
        estimate_fat_loss_days(60.0, 35.0, 0.0, &BioTuning::default()),
        EstimateDays::Unreachable
    );
    let nan_est = estimate_bio_guide(&BioGuideInput {
        body_fat: f32::NAN,
        trust: f32::INFINITY,
        bmr_per_hour: f32::NEG_INFINITY,
        meal_kcal: 0.0,
        treat_tube_kcal: -10.0,
        extra_treats_per_day: 0,
        diet_deficit_kcal_per_day: f32::NAN,
        ..BioGuideInput::default()
    });
    assert!(nan_est.daily_maintenance_kcal.is_finite());
    assert!(nan_est.maintenance_meals_per_day.is_finite());
    assert_eq!(nan_est.days_to_round_zone, EstimateDays::Unreachable);
}

#[test]
fn audit_formatting_and_ring_buffer_match_phase2_contract() {
    assert_eq!(BIO_LOG_TARGET, "bio");
    assert_eq!(BioAuditEvent::TrustDelta.default_level(), BioLogLevel::Info);
    assert_eq!(
        BioAuditEvent::MetabolicDigest.default_level(),
        BioLogLevel::Debug
    );
    assert_eq!(BioLogLevel::Info.as_str(), "info");
    assert_eq!(BioLogLevel::Debug.as_str(), "debug");

    let trust_entry = BioAuditEntry::new(BioAuditEvent::TrustDelta, "respect_boundary")
        .with_field(BioAuditField::delta("trust", 54.20, 54.45, 2))
        .with_field(BioAuditField::ratio("daily", 1.10, 5.00, 2));
    assert_eq!(
        trust_entry.format_line(),
        "event=trust_delta reason=respect_boundary trust=54.20->54.45(+0.25) daily=1.10/5.00"
    );

    let refuse_entry = BioAuditEntry::new(BioAuditEvent::FeedRefusedSatiated, "satiation_high")
        .with_field(BioAuditField::text("food", "treat_tube"))
        .with_field(BioAuditField::float("fullness", 0.68, 2))
        .with_field(BioAuditField::float("satiation", 0.96, 2));
    assert_eq!(
        refuse_entry.format_line(),
        "event=feed_refused_satiated reason=satiation_high food=treat_tube fullness=0.68 satiation=0.96"
    );

    let mut ring = BioAuditRing::default();
    assert!(ring.is_empty());
    for i in 0..(MAX_RECENT_BIO_LOGS + 3) {
        ring.push(
            BioAuditEntry::new(BioAuditEvent::HabitUpdate, "play_complete")
                .with_field(BioAuditField::text("habit", format!("slot_{i}"))),
        );
    }
    assert_eq!(ring.len(), MAX_RECENT_BIO_LOGS);
    let lines = ring.formatted_lines();
    assert_eq!(lines.len(), MAX_RECENT_BIO_LOGS);
    assert!(lines[0].contains("habit=slot_3"));
    assert!(lines[MAX_RECENT_BIO_LOGS - 1].contains("habit=slot_12"));

    ring.clear();
    assert!(ring.is_empty());
}

#[test]
fn debug_snapshot_sanitizes_all_four_sections_and_time_steps() {
    let state = BioStateWrite {
        body_fat: 120.0,
        muscle: -10.0,
        stomach_fullness: 1.5,
        treat_satiation: f32::NAN,
        energy_balance: 999.0,
        social_battery: -0.5,
        trust: 85.0,
        affect: [1.2, -0.3, f32::INFINITY],
    };
    let mut tuning = BioTuning::default();
    tuning.apply_pace_preset(GrowthPacePreset::Gentle);
    let telemetry = BioTelemetrySnapshot {
        bmr_per_hour: 9.5,
        energy_balance: 40.0,
        daily_active_kcal: 20.0,
        effective_softness: 68.0,
        effective_dependency: 72.0,
        effective_lively: 42.0,
        habits: PlayHabitsSnapshot {
            yarn_ball: 2.5,
            peek_box: 0.2,
            sunbath: f32::NAN,
            cozy_nest: 1.3,
            scratch_break: 0.9,
        },
        owner_peak_hour_offset: 6.0,
        overstimulated: true,
        belly_unlocked: true,
        recent_bio_logs: vec![BioAuditEntry::new(
            BioAuditEvent::BellyTrustUnlocked,
            "trust_threshold",
        )],
    };

    let snap = BioDebugSnapshot::build(state, tuning, telemetry);
    assert_eq!(snap.state.body_fat, 100.0);
    assert_eq!(snap.state.muscle, 0.0);
    assert_eq!(snap.state.stomach_fullness, 1.0);
    assert_eq!(snap.state.treat_satiation, 0.0);
    assert_eq!(snap.state.energy_balance, ENERGY_BALANCE_RANGE.1);
    assert_eq!(snap.state.social_battery, 0.0);
    assert_eq!(snap.state.trust, 85.0);
    assert_eq!(snap.state.affect, [1.0, 0.0, 0.0]);
    assert_eq!(snap.override_banner, Some(BIO_TUNING_OVERRIDE_BANNER));
    assert_eq!(snap.telemetry.habits.yarn_ball, PLAY_HABIT_RANGE.1);
    assert_eq!(snap.telemetry.habits.peek_box, PLAY_HABIT_RANGE.0);
    assert_eq!(snap.telemetry.habits.sunbath, 1.0);
    assert_eq!(
        snap.telemetry.owner_peak_hour_offset,
        OWNER_PEAK_OFFSET_RANGE.1
    );
    assert_eq!(
        snap.guide.days_to_unlock_belly,
        EstimateDays::AlreadyReached
    );
    assert_eq!(snap.telemetry.recent_bio_logs.len(), 1);

    assert_eq!(BioTimeStep::ALL.len(), 4);
    assert!(!BioTimeStep::Plus1Hour.uses_offline_catchup());
    assert!(BioTimeStep::Overnight8Hours.uses_offline_catchup());
    assert_eq!(BioTimeStep::Overnight8Hours.hours(), 8.0);
    assert_eq!(BioTimeStep::Offline3Days.seconds(), 259_200);
    assert_eq!(BioTimeStep::Offline3Days.label(), "+3d 离线");
    assert_eq!(BioTimeStep::Plus24Hours.key(), "plus_24h");

    let actions = [
        BioDebugAction::ApplyState(snap.state),
        BioDebugAction::ApplyTuning(snap.tuning),
        BioDebugAction::SetGrowthPacePreset(GrowthPacePreset::Turbo),
        BioDebugAction::ResetTuning,
        BioDebugAction::FastForward(BioTimeStep::Plus1Hour),
    ];
    assert_eq!(actions.len(), 5);
}
