//! Phase 2 依恋信任、习得玩耍偏好与主人作息昼夜偏移纯模型单元测试。

use crate::time::{LocalDay, LocalTime, MonoMs};

use super::{
    bonding::{
        BELLY_CAUTIOUS_PROTEST_MS, BELLY_FORBIDDEN_PROTEST_MS, BELLY_UNLOCKED_PURR_RATE,
        BellyBoundary, DEFAULT_GROWTH_PACE, HELD_CURL_TRUST_MULT, HELD_STRUGGLE_TRUST_MULT,
        PlayTrustKind, TRUST_BELLY_UNLOCK_THRESHOLD, TRUST_DAILY_CAP_MAX, TRUST_DAILY_CAP_MIN,
        TRUST_FORCE_PET_COOLDOWN_MS, TRUST_INITIAL, TRUST_PLAY_COOLDOWN_MS,
        TRUST_SENSITIVE_PROTEST_COOLDOWN_MS, TailReaction, TrustBlockReason, TrustEvent,
        TrustState, daily_trust_cap,
    },
    circadian::{
        CircadianTracker, OWNER_PEAK_EMA_ALPHA, OWNER_PEAK_OFFSET_MAX_HOURS,
        OWNER_PEAK_OFFSET_MIN_HOURS, signed_hour_diff,
    },
    habits::{
        PLAY_HABIT_INITIAL, PLAY_HABIT_KINDS, PLAY_HABIT_MAX, PLAY_HABIT_MEAN_REVERT_RATE,
        PLAY_HABIT_MIN, PLAY_HABIT_REINFORCE_STEP, PlayHabitKind, PlayHabits,
    },
};

fn day(offset: u32) -> LocalDay {
    LocalDay(20_260_101 + offset)
}

#[test]
fn daily_trust_cap_matches_realistic_and_desktop_paces() {
    assert!((daily_trust_cap(1.0) - 2.5).abs() < 1e-6);
    assert!((daily_trust_cap(5.0) - 5.0).abs() < 1e-6);
    assert!((daily_trust_cap(DEFAULT_GROWTH_PACE) - TRUST_DAILY_CAP_MAX).abs() < 1e-6);
    assert!((daily_trust_cap(0.0) - TRUST_DAILY_CAP_MIN).abs() < 1e-6);
    assert!((daily_trust_cap(-3.0) - TRUST_DAILY_CAP_MIN).abs() < 1e-6);
    assert!((daily_trust_cap(f32::NAN) - TRUST_DAILY_CAP_MAX).abs() < 1e-6);
    assert!((daily_trust_cap(f32::INFINITY) - TRUST_DAILY_CAP_MAX).abs() < 1e-6);

    let pace_mid = daily_trust_cap(2.5);
    assert!(pace_mid > TRUST_DAILY_CAP_MIN && pace_mid < TRUST_DAILY_CAP_MAX);
    assert!((daily_trust_cap(20.0) - TRUST_DAILY_CAP_MAX).abs() < 1e-6);
}

#[test]
fn trust_daily_cap_strictly_bounds_gain_for_5x_and_1x() {
    // 5.0x 桌宠档：单日正向增量严格封顶 +5.0。
    let mut state_5x = TrustState::new();
    assert_eq!(state_5x.value(), TRUST_INITIAL);
    let mut now = 1_000u64;
    for _ in 0..40 {
        state_5x.apply_event(TrustEvent::FeedHungry, day(0), MonoMs(now), 5.0);
        now += 1_000;
    }
    assert!((state_5x.value() - (TRUST_INITIAL + 5.0)).abs() < 1e-5);
    assert!((state_5x.daily_gain_used() - 5.0).abs() < 1e-5);
    let blocked = state_5x.apply_event(TrustEvent::DrinkTogether, day(0), MonoMs(now), 5.0);
    assert_eq!(blocked.blocked, Some(TrustBlockReason::DailyCapReached));
    assert!(!blocked.changed());

    // 跨日后额度清零，可继续增长。
    let next_day =
        state_5x.apply_event(TrustEvent::DrinkTogether, day(1), MonoMs(now + 1_000), 5.0);
    assert!(next_day.blocked.is_none());
    assert!((next_day.delta - 0.25).abs() < 1e-5);

    // 1.0x 写实档：单日正向增量严格封顶 +2.5。
    let mut state_1x = TrustState::new();
    for i in 0..30u64 {
        state_1x.apply_event(
            TrustEvent::FeedHungry,
            day(0),
            MonoMs(1_000 + i * 1_000),
            1.0,
        );
    }
    assert!((state_1x.value() - (TRUST_INITIAL + 2.5)).abs() < 1e-5);
    assert!((state_1x.daily_gain_used() - 2.5).abs() < 1e-5);
}

#[test]
fn trust_belly_unlock_takes_at_least_9_days_at_5x_and_fires_first_unlock_once() {
    let mut state = TrustState::new();
    assert_eq!(state.days_to_belly_unlock(5.0), 9);
    assert_eq!(state.days_to_belly_unlock(1.0), 18);

    let mut unlock_count = 0u32;
    let mut unlock_day = None;
    let mut now = 1_000u64;
    for d in 0..10u32 {
        for _ in 0..20 {
            let out = state.apply_event(TrustEvent::FeedHungry, day(d), MonoMs(now), 5.0);
            now += 1_000;
            if out.belly_first_unlocked {
                unlock_count += 1;
                unlock_day = Some(d + 1);
            }
        }
        if d + 1 == 3 {
            assert!((state.value() - 50.0).abs() < 1e-4);
            assert!(!state.is_belly_unlocked(0.0, false, false, false));
        }
        if d + 1 == 8 {
            assert!((state.value() - 75.0).abs() < 1e-4);
            assert!(!state.is_belly_unlocked(0.0, false, false, false));
        }
    }
    assert_eq!(unlock_day, Some(9));
    assert_eq!(unlock_count, 1);
    assert!(state.belly_ever_unlocked());
    assert_eq!(state.days_to_belly_unlock(5.0), 0);
    assert!(state.is_belly_unlocked(0.0, false, false, false));
}

#[test]
fn trust_boundary_thresholds_belly_77_9_vs_78_0_tail_and_held() {
    let mut state = TrustState::new();

    // trust < 55: 经典禁区 320ms
    state.set_value(54.9);
    assert_eq!(
        state.belly_boundary(0.0, false, false, false),
        BellyBoundary::Forbidden {
            protest_ms: BELLY_FORBIDDEN_PROTEST_MS
        }
    );
    assert_eq!(state.tail_reaction(), TailReaction::FierceSwat);
    assert_eq!(state.held_weight_mod().curl_mult, 1.0);
    assert_eq!(state.held_weight_mod().struggle_mult, 1.0);

    // 55 <= trust < 78: 过渡试探期 900ms，77.9 绝不解锁
    state.set_value(55.0);
    assert_eq!(
        state.belly_boundary(0.0, false, false, false),
        BellyBoundary::Cautious {
            protest_ms: BELLY_CAUTIOUS_PROTEST_MS
        }
    );
    state.set_value(65.0);
    assert!((state.held_weight_mod().curl_mult - HELD_CURL_TRUST_MULT).abs() < 1e-6);
    assert!((state.held_weight_mod().struggle_mult - HELD_STRUGGLE_TRUST_MULT).abs() < 1e-6);

    state.set_value(75.0);
    assert_eq!(state.tail_reaction(), TailReaction::GentlePullAway);

    state.set_value(77.9);
    assert_eq!(
        state.belly_boundary(0.0, false, false, false),
        BellyBoundary::Cautious {
            protest_ms: BELLY_CAUTIOUS_PROTEST_MS
        }
    );
    assert!(!state.is_belly_unlocked(0.0, false, false, false));

    // trust >= 78.0: 舒适区呼噜速率 0.65，但在愤怒/过刺激/低电量/粗暴快划时收回
    state.set_value(TRUST_BELLY_UNLOCK_THRESHOLD);
    let comfort = state.belly_boundary(0.19, false, false, false);
    assert_eq!(
        comfort,
        BellyBoundary::Comfort {
            purr_rate: BELLY_UNLOCKED_PURR_RATE
        }
    );
    assert!(comfort.is_comfort());
    assert_eq!(comfort.protest_ms(), None);

    assert!(!state.is_belly_unlocked(0.20, false, false, false));
    assert!(!state.is_belly_unlocked(f32::NAN, false, false, false));
    assert!(!state.is_belly_unlocked(0.0, true, false, false));
    assert!(!state.is_belly_unlocked(0.0, false, true, false));
    assert!(!state.is_belly_unlocked(0.0, false, false, true));
}

#[test]
fn trust_cooldowns_session_dedup_and_rough_event_gate() {
    let mut state = TrustState::new();
    let d0 = day(0);

    // 舒适区呼噜：同一次连抚只计 1 次，结束连抚后才可再计。
    let p1 = state.apply_event(TrustEvent::ComfortPurr, d0, MonoMs(1_000), 5.0);
    assert!((p1.delta - 0.35).abs() < 1e-5);
    let p2 = state.apply_event(TrustEvent::ComfortPurr, d0, MonoMs(2_000), 5.0);
    assert_eq!(p2.blocked, Some(TrustBlockReason::SessionAlreadyRewarded));
    state.end_pet_session();
    let p3 = state.apply_event(TrustEvent::ComfortPurr, d0, MonoMs(3_000), 5.0);
    assert!((p3.delta - 0.35).abs() < 1e-5);

    // 陪玩互动：同类 15 分钟冷却，不同类互不阻塞。
    let l1 = state.apply_event(
        TrustEvent::PlayInteract(PlayTrustKind::Laser),
        d0,
        MonoMs(10_000),
        5.0,
    );
    assert!((l1.delta - 0.30).abs() < 1e-5);
    let l2 = state.apply_event(
        TrustEvent::PlayInteract(PlayTrustKind::Laser),
        d0,
        MonoMs(10_000 + TRUST_PLAY_COOLDOWN_MS - 1),
        5.0,
    );
    assert_eq!(l2.blocked, Some(TrustBlockReason::Cooldown));
    let y1 = state.apply_event(
        TrustEvent::PlayInteract(PlayTrustKind::YarnBall),
        d0,
        MonoMs(20_000),
        5.0,
    );
    assert!((y1.delta - 0.30).abs() < 1e-5);
    let l3 = state.apply_event(
        TrustEvent::PlayInteract(PlayTrustKind::Laser),
        d0,
        MonoMs(10_000 + TRUST_PLAY_COOLDOWN_MS),
        5.0,
    );
    assert!((l3.delta - 0.30).abs() < 1e-5);

    // 敏感区抗议：8 秒冷却，并阻断当日日常陪伴奖励。
    let s1 = state.apply_event(TrustEvent::SensitiveProtest, d0, MonoMs(1_000_000), 5.0);
    assert!((s1.delta + 0.80).abs() < 1e-5);
    let s2 = state.apply_event(
        TrustEvent::SensitiveProtest,
        d0,
        MonoMs(1_000_000 + TRUST_SENSITIVE_PROTEST_COOLDOWN_MS - 1),
        5.0,
    );
    assert_eq!(s2.blocked, Some(TrustBlockReason::Cooldown));

    let comp_blocked = state.apply_event(TrustEvent::DailyCompany, d0, MonoMs(1_010_000), 5.0);
    assert_eq!(
        comp_blocked.blocked,
        Some(TrustBlockReason::RoughEventToday)
    );

    // 拎起摇晃：每次拎起最多扣 1 次。
    let h1 = state.apply_event(TrustEvent::DragShake, d0, MonoMs(1_020_000), 5.0);
    assert!((h1.delta + 1.20).abs() < 1e-5);
    let h2 = state.apply_event(TrustEvent::DragShake, d0, MonoMs(1_025_000), 5.0);
    assert_eq!(h2.blocked, Some(TrustBlockReason::HoldAlreadyPenalized));
    state.end_hold_session();
    let h3 = state.apply_event(TrustEvent::DragShake, d0, MonoMs(1_030_000), 5.0);
    assert!((h3.delta + 1.20).abs() < 1e-5);

    // 过刺激强行追摸：30 秒冷却。
    let f1 = state.apply_event(
        TrustEvent::OverstimulatedForcePet,
        d0,
        MonoMs(2_000_000),
        5.0,
    );
    assert!((f1.delta + 0.50).abs() < 1e-5);
    let f2 = state.apply_event(
        TrustEvent::OverstimulatedForcePet,
        d0,
        MonoMs(2_000_000 + TRUST_FORCE_PET_COOLDOWN_MS - 1),
        5.0,
    );
    assert_eq!(f2.blocked, Some(TrustBlockReason::Cooldown));
    let f3 = state.apply_event(
        TrustEvent::OverstimulatedForcePet,
        d0,
        MonoMs(2_000_000 + TRUST_FORCE_PET_COOLDOWN_MS),
        5.0,
    );
    assert!((f3.delta + 0.50).abs() < 1e-5);

    // 跨日后无粗暴事件，日常陪伴奖励仅当日首次生效。
    let d1 = day(1);
    let c1 = state.apply_event(TrustEvent::DailyCompany, d1, MonoMs(3_000_000), 5.0);
    assert!((c1.delta - 0.40).abs() < 1e-5);
    let c2 = state.apply_event(TrustEvent::DailyCompany, d1, MonoMs(3_005_000), 5.0);
    assert_eq!(c2.blocked, Some(TrustBlockReason::DailyAlreadyAwarded));
}

#[test]
fn trust_offline_decay_respects_grace_period_and_dual_floor() {
    // 高峰值猫（peak = 90）：离线保底为 max(90 * 0.60, 20.0) = 54.0。
    let mut high = TrustState::from_persisted(90.0, 90.0);
    assert!((high.offline_floor() - 54.0).abs() < 1e-5);

    let grace = high.apply_event(
        TrustEvent::OfflineDecay {
            elapsed_hours: 24.0,
        },
        day(1),
        MonoMs(1_000),
        5.0,
    );
    assert_eq!(grace.blocked, Some(TrustBlockReason::OfflineFloorOrGrace));
    assert!((high.value() - 90.0).abs() < 1e-5);

    let two_days = high.apply_event(
        TrustEvent::OfflineDecay {
            elapsed_hours: 48.0,
        },
        day(3),
        MonoMs(2_000),
        5.0,
    );
    assert!((two_days.delta + 0.20).abs() < 1e-5);
    assert!((high.value() - 89.8).abs() < 1e-5);

    // 极长离线一年：严格停在 54.0 峰值保底。
    high.apply_event(
        TrustEvent::OfflineDecay {
            elapsed_hours: 365.0 * 24.0,
        },
        day(40),
        MonoMs(3_000),
        5.0,
    );
    assert!((high.value() - 54.0).abs() < 1e-5);

    // 低峰值猫（peak = 30）：离线保底为 max(18.0, 20.0) = 20.0。
    let mut low = TrustState::from_persisted(30.0, 30.0);
    assert!((low.offline_floor() - 20.0).abs() < 1e-5);
    low.apply_event(
        TrustEvent::OfflineDecay {
            elapsed_hours: 365.0 * 24.0,
        },
        day(40),
        MonoMs(3_000),
        5.0,
    );
    assert!((low.value() - 20.0).abs() < 1e-5);
}

#[test]
fn trust_sanitize_and_bio_log_format() {
    let broken = TrustState::from_persisted(f32::NAN, f32::INFINITY);
    assert_eq!(broken.value(), TRUST_INITIAL);
    assert_eq!(broken.peak(), TRUST_INITIAL);

    let mut state = TrustState::from_persisted(54.20, 54.20);
    let out = state.apply_event(TrustEvent::RespectBoundary, day(0), MonoMs(5_000), 5.0);
    assert_eq!(
        out.format_bio_log(),
        "event=trust_delta reason=respect_boundary trust=54.20->54.45(+0.25) daily=0.25/5.00"
    );
}

#[test]
fn play_habits_ema_bounds_mean_reversion_and_sanitize() {
    let mut habits = PlayHabits::new();
    for kind in PLAY_HABIT_KINDS {
        assert_eq!(habits.weight(kind), PLAY_HABIT_INITIAL);
        assert_eq!(PlayHabitKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(PlayHabitKind::parse("unknown"), None);
    assert_eq!(habits.favorite(), None);

    // 单次强化 +0.06。
    let u = habits.record_engagement(PlayHabitKind::YarnBall);
    assert!((u.before - 1.00).abs() < 1e-6);
    assert!((u.after - (1.00 + PLAY_HABIT_REINFORCE_STEP)).abs() < 1e-6);
    assert_eq!(
        u.format_bio_log(),
        "event=habit_update reason=engagement habit=yarn_ball weight=1.00->1.06(+0.06)"
    );
    assert_eq!(
        habits.favorite().map(|(k, _)| k),
        Some(PlayHabitKind::YarnBall)
    );

    // 连续高频强化封顶 1.80，且非目标项向 1.00 均值回归。
    habits.set(PlayHabitKind::PeekBox, 1.60);
    habits.set(PlayHabitKind::Sunbath, 0.70);
    let peek_before = habits.weight(PlayHabitKind::PeekBox);
    let sun_before = habits.weight(PlayHabitKind::Sunbath);
    habits.record_engagement(PlayHabitKind::YarnBall);
    let expected_peek = peek_before + (1.0 - peek_before) * PLAY_HABIT_MEAN_REVERT_RATE;
    let expected_sun = sun_before + (1.0 - sun_before) * PLAY_HABIT_MEAN_REVERT_RATE;
    assert!((habits.weight(PlayHabitKind::PeekBox) - expected_peek).abs() < 1e-6);
    assert!((habits.weight(PlayHabitKind::Sunbath) - expected_sun).abs() < 1e-6);

    for _ in 0..100 {
        habits.record_engagement(PlayHabitKind::YarnBall);
        for w in habits.weights() {
            assert!((PLAY_HABIT_MIN..=PLAY_HABIT_MAX).contains(&w));
        }
    }
    assert!((habits.weight(PlayHabitKind::YarnBall) - PLAY_HABIT_MAX).abs() < 1e-6);

    // 消毒非法值与越界值。
    let dirty = PlayHabits {
        yarn_ball: f32::NAN,
        peek_box: f32::INFINITY,
        sunbath: -5.0,
        cozy_nest: 0.2,
        scratch_break: 9.9,
    }
    .sanitized();
    assert_eq!(dirty.yarn_ball, PLAY_HABIT_INITIAL);
    assert_eq!(dirty.peek_box, PLAY_HABIT_INITIAL);
    assert_eq!(dirty.sunbath, PLAY_HABIT_MIN);
    assert_eq!(dirty.cozy_nest, PLAY_HABIT_MIN);
    assert_eq!(dirty.scratch_break, PLAY_HABIT_MAX);
}

#[test]
fn circadian_circular_mean_slow_ema_bounds_and_effective_hour() {
    let mut tracker = CircadianTracker::new();
    assert_eq!(tracker.offset_hours(), 0.0);
    assert_eq!(tracker.effective_local_hour(23), 23);
    assert_eq!(
        tracker.effective_hour_from_time(LocalTime(23 * 3600 + 1800)),
        23
    );

    // 跨午夜循环均值：23:30 与 00:30 均值应为 00:00（而非 12:00）。
    tracker.record_activity(day(0), 23.5, 1.0);
    tracker.record_activity(day(0), 0.5, 1.0);
    let u = tracker
        .commit_day()
        .expect("cross-midnight samples should commit");
    assert!(
        u.mean_active_hour < 0.05 || u.mean_active_hour > 23.95,
        "mean={}",
        u.mean_active_hour
    );
    assert!(u.after_offset_hours > 0.0);
    assert!(
        u.format_bio_log()
            .starts_with("event=circadian_update reason=daily_ema")
    );

    // 全天对称均匀采样（06:00 与 18:00 等权）：无方向峰值，跳过更新不破坏偏移。
    let before_uniform = tracker.offset_hours();
    tracker.record_activity(day(1), 6.0, 1.0);
    tracker.record_activity(day(1), 18.0, 1.0);
    assert!(tracker.commit_day().is_none());
    assert_eq!(tracker.offset_hours(), before_uniform);

    // 夜猫子画像（每晚 20:00-22:00 活跃）：14 天约达半程，90 天平稳逼近但不超 +2.5h。
    let mut owl = CircadianTracker::new();
    for d in 0..90u32 {
        owl.record_activity(day(d), 20.0, 1.0);
        owl.record_activity(day(d), 21.0, 1.0);
        owl.record_activity(day(d), 22.0, 1.0);
        let upd = owl.commit_day().expect("owl day should commit");
        assert!(
            (OWNER_PEAK_OFFSET_MIN_HOURS..=OWNER_PEAK_OFFSET_MAX_HOURS)
                .contains(&upd.after_offset_hours)
        );
        if d + 1 == 14 {
            let expected_14 = 2.5 * (1.0 - (1.0 - OWNER_PEAK_EMA_ALPHA).powi(14));
            assert!((owl.offset_hours() - expected_14).abs() < 1e-3);
        }
    }
    assert!(owl.offset_hours() > 2.40 && owl.offset_hours() <= OWNER_PEAK_OFFSET_MAX_HOURS);

    // 早起画像（每日 07:00-09:00 活跃）：负向偏移且不低于 -2.5h。
    let mut lark = CircadianTracker::new();
    for d in 0..90u32 {
        lark.record_activity(day(d), 7.5, 1.0);
        lark.record_activity(day(d), 8.5, 1.0);
        // 跨日触发自动结算。
        if d > 0 {
            assert!(lark.offset_hours() < 0.0);
        }
    }
    lark.commit_day();
    assert!(lark.offset_hours() < -2.40 && lark.offset_hours() >= OWNER_PEAK_OFFSET_MIN_HOURS);

    // 有效小时映射方向校验：+2.0h 偏移把 23:00 推迟为 21:00，-2.0h 把 06:00 提前为 08:00。
    let late = CircadianTracker::from_offset(2.0);
    assert_eq!(late.effective_local_hour(23), 21);
    assert_eq!(late.effective_local_hour(1), 23);
    assert!((late.effective_hour_f32(23.5) - 21.5).abs() < 1e-5);

    let early = CircadianTracker::from_offset(-2.0);
    assert_eq!(early.effective_local_hour(6), 8);
    assert_eq!(early.effective_local_hour(21), 23);

    // 非法输入消毒与有符号圆周差。
    assert_eq!(CircadianTracker::from_offset(f32::NAN).offset_hours(), 0.0);
    assert_eq!(
        CircadianTracker::from_offset(99.0).offset_hours(),
        OWNER_PEAK_OFFSET_MAX_HOURS
    );
    assert_eq!(
        CircadianTracker::from_offset(-99.0).offset_hours(),
        OWNER_PEAK_OFFSET_MIN_HOURS
    );
    assert!((signed_hour_diff(1.0, 23.0) - 2.0).abs() < 1e-5);
    assert!((signed_hour_diff(23.0, 1.0) + 2.0).abs() < 1e-5);
}
