//! Phase 2 全链路无头验收仿真（`bio_sim_phase2`）：验证长期信任曲线与露肚皮解锁、玩耍偏好分化、昼夜作息收敛、触碰边界与快照持久化。

use whisker_core::{
    effect::Effect,
    event::{Event, PeekBoxCommand, YarnCommand},
    geom::{Point, Rect},
    logging::LogLevel,
    stats::{
        Action, GrowthPace,
        bonding::{
            BELLY_UNLOCKED_PURR_RATE, BellyBoundary, TRUST_BELLY_UNLOCK_THRESHOLD,
            TRUST_RESPECT_BOUNDARY_MS, TailReaction,
        },
        circadian::{OWNER_PEAK_OFFSET_MAX_HOURS, OWNER_PEAK_OFFSET_MIN_HOURS},
        habits::{PLAY_HABIT_MAX, PLAY_HABIT_MIN, PlayHabitKind, PlayHabits},
    },
    time::{MonoMs, UnixMs},
    world::{AUTO_DRINK_IDLE_MS, AUTO_EAT_IDLE_MS, PetZone, World},
};

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 86_400_000;
const BASE_UNIX_MS: u64 = 1_767_225_600_000; // 2026-01-01 00:00:00 UTC (08:00 UTC+8)
const TZ_SHANGHAI: i32 = 8 * 3600;

fn new_world(seed: u64) -> World {
    let mut w = World::new(
        Point::new(400, 752),
        Point::new(192, 288),
        Rect::new(0, 0, 1920, 1040),
        seed,
    );
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn has_bio_log(fx: &[Effect], needle: &str) -> bool {
    fx.iter().any(|e| {
        matches!(e, Effect::Log { level: LogLevel::Info, target, message }
            if target == "bio" && message.contains(needle))
    })
}

fn simulate_positive_care_days(pace: GrowthPace, max_days: u32) -> (World, Option<u32>, bool) {
    let mut world = new_world(0x2B00_0001);
    world.set_growth_pace(pace);
    let mut unix_ms = BASE_UNIX_MS;
    let mut mono_ms = 1_000u64;
    let mut unlock_day = None;
    let mut saw_unlock_log = false;

    for day in 1..=max_days {
        for slot in 0..8u32 {
            // 推进 30 分钟让饥饿回升并满足陪玩冷却，同时累计当日 2h 在线陪伴。
            for _ in 0..30 {
                unix_ms += MINUTE_MS;
                mono_ms += MINUTE_MS;
                let fx = world.advance_bio_step(
                    UnixMs(unix_ms),
                    MonoMs(mono_ms),
                    MINUTE_MS,
                    TZ_SHANGHAI,
                );
                if has_bio_log(&fx, "belly_trust_unlocked") {
                    saw_unlock_log = true;
                }
            }
            // 不调用 restore() 以免重置 TrustState 当日封顶计数；靠 20h 睡眠自然回升饥饿 + 多通道互动触发日封顶。
            let actions = [
                Event::Action(Action::Eat),
                Event::Action(Action::Drink),
                Event::Action(Action::Pet),
                Event::Action(Action::Play),
                Event::YarnBall(YarnCommand::Spawn),
                Event::YarnBall(YarnCommand::Stop),
                Event::PeekBox(PeekBoxCommand::Start),
                Event::PeekBox(PeekBoxCommand::Stop),
            ];
            for ev in actions {
                let fx = world.handle(ev);
                if has_bio_log(&fx, "belly_trust_unlocked") {
                    saw_unlock_log = true;
                }
            }
            if slot == 7 {
                // 睡过夜 20 小时（<= 24h，不触发离线衰减），跨入下一自然日。
                let off_ms = 20 * HOUR_MS;
                let fx = world.handle(Event::CatchUp { elapsed_ms: off_ms });
                assert!(!has_bio_log(&fx, "reason=offline_decay"));
                unix_ms += off_ms;
                mono_ms += off_ms;
            }
        }
        if unlock_day.is_none() && world.trust_state().value() >= TRUST_BELLY_UNLOCK_THRESHOLD {
            unlock_day = Some(day);
        }
    }
    (world, unlock_day, saw_unlock_log)
}

#[test]
fn trust_5x_unlocks_belly_in_about_9_days_and_1x_is_slower() {
    let (w5, unlock_5x, saw_log_5x) = simulate_positive_care_days(GrowthPace::Standard, 12);
    let (w1, unlock_1x_by_12, _) = simulate_positive_care_days(GrowthPace::Slow, 12);

    assert_eq!(
        unlock_5x,
        Some(9),
        "5.0x 持续正向照顾应在第 9 天解锁露肚皮（35 -> >=78，日封顶 +5.0）"
    );
    assert!(
        saw_log_5x,
        "首次解锁露肚皮必须产出 belly_trust_unlocked 日志"
    );
    assert!(w5.trust_state().value() >= TRUST_BELLY_UNLOCK_THRESHOLD);
    assert!(w5.trust_state().belly_ever_unlocked());
    assert!(
        unlock_1x_by_12.is_none() && w1.trust_state().value() < w5.trust_state().value() - 10.0,
        "1.0x 应显著慢于 5.0x：w1={:.2}, w5={:.2}",
        w1.trust_state().value(),
        w5.trust_state().value()
    );

    // 验证 5.0x 解锁后肚皮开放为舒适区（purr_rate == 0.65），抚摸肚皮产生呼噜而不抗议。
    let mut unlocked = new_world(0x2B00_0002);
    unlocked.set_trust(80.0);
    assert_eq!(
        unlocked
            .trust_state()
            .belly_boundary(0.0, false, false, false),
        BellyBoundary::Comfort {
            purr_rate: BELLY_UNLOCKED_PURR_RATE
        }
    );
    let mut t = 1_000u64;
    for i in 0..32 {
        let dx = if i % 2 == 0 { 95 } else { 115 };
        unlocked.handle(Event::Cursor {
            pos: Point::new(unlocked.pos.x + dx, unlocked.pos.y + 220),
            on_body: true,
        });
        t += 50;
        let _ = unlocked.handle(Event::Tick { now: MonoMs(t) });
    }
    let st = unlocked.petting_status();
    assert_eq!(st.zone, Some(PetZone::Belly));
    assert_eq!(st.sensitive_protest_count, 0, "解锁后轻抚肚皮不应触发抗议");
    assert!(st.purring, "解锁后轻抚肚皮应进入舒适呼噜态");
}

#[test]
fn belly_cautious_tail_soften_boundary_respect_drag_shake_and_offline_decay() {
    // 1. 过渡试探期（55..78）：900ms 试探，500ms 不抗议，950ms 后抗议并扣信任。
    let mut w = new_world(0x2B00_0010);
    w.set_trust(65.0);
    let mut t = 1_000u64;
    for i in 0..10 {
        let dx = if i % 2 == 0 { 95 } else { 110 };
        w.handle(Event::Cursor {
            pos: Point::new(w.pos.x + dx, w.pos.y + 220),
            on_body: true,
        });
        t += 50;
        let _ = w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(
        w.petting_status().sensitive_protest_count,
        0,
        "试探期 500ms 内不应提前抗议"
    );
    let mut protested = false;
    for i in 0..12 {
        let dx = if i % 2 == 0 { 95 } else { 110 };
        w.handle(Event::Cursor {
            pos: Point::new(w.pos.x + dx, w.pos.y + 220),
            on_body: true,
        });
        t += 50;
        let fx = w.handle(Event::Tick { now: MonoMs(t) });
        if has_bio_log(&fx, "reason=sensitive_protest") {
            protested = true;
            break;
        }
    }
    assert!(protested && w.trust_state().value() < 65.0);

    // 2. 高信任（>=75）尾巴软化为 GentlePullAway（微动作 TailTipFlick，而非 FierceSwat 的 EarFlatten）。
    let mut wt = new_world(0x2B00_0011);
    wt.set_trust(80.0);
    assert_eq!(
        wt.trust_state().tail_reaction(),
        TailReaction::GentlePullAway
    );
    wt.handle(Event::Cursor {
        pos: Point::new(wt.pos.x + 20, wt.pos.y + 150),
        on_body: true,
    });
    let fx_tail = wt.handle(Event::Poke {
        annoyed: false,
        now: MonoMs(2_000),
    });
    assert!(has_bio_log(&fx_tail, "reason=sensitive_protest"));
    assert!(
        fx_tail
            .iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if text.contains("轻轻碰一下"))),
        "高信任尾巴应软化为轻柔提示而非凶凶抗议"
    );
    assert!(wt.affect().anger < 0.15, "高信任尾巴怒气增量应显著柔和");

    // 3. 过刺激走开理毛后 >= 60s 无强追触发 RespectBoundary；若强追则触发 OverstimulatedForcePet。
    let mut ws = new_world(0x2B00_0012);
    let mut st = 1_000u64;
    for i in 0..400 {
        let dx = if i % 2 == 0 { 145 } else { 155 };
        ws.handle(Event::Cursor {
            pos: Point::new(ws.pos.x + dx, ws.pos.y + 80),
            on_body: true,
        });
        st += 100;
        ws.handle(Event::Tick { now: MonoMs(st) });
        if ws.social_battery().overstimulated {
            break;
        }
    }
    assert!(ws.social_battery().overstimulated);
    ws.handle(Event::Cursor {
        pos: Point::new(ws.pos.x - 50, ws.pos.y - 50),
        on_body: false,
    });
    let before_boundary = ws.trust_state().value();
    st += TRUST_RESPECT_BOUNDARY_MS + 1_000;
    let fx_resp = ws.handle(Event::Tick { now: MonoMs(st) });
    assert!(
        has_bio_log(&fx_resp, "reason=respect_boundary")
            && ws.trust_state().value() > before_boundary,
        "过刺激后静候 >= 60s 应奖励 RespectBoundary"
    );

    // 4. 在线自主兜底不加 trust；离线超 24h 触发 OfflineDecay 且遵守峰值保底。
    let mut wo = new_world(0x2B00_0013);
    wo.set_trust(80.0);
    let mut snap = wo.snapshot();
    snap.needs.hunger = 90.0;
    snap.needs.thirst = 90.0;
    wo.restore(snap);
    let _ = wo.advance_bio_step(UnixMs(BASE_UNIX_MS), MonoMs(1_000), MINUTE_MS, TZ_SHANGHAI);
    let trust_before_self_care = wo.trust_state().value();
    let idle_jump = AUTO_EAT_IDLE_MS.max(AUTO_DRINK_IDLE_MS) + MINUTE_MS;
    let fx_sc = wo.advance_bio_step(
        UnixMs(BASE_UNIX_MS + idle_jump),
        MonoMs(1_000 + idle_jump),
        MINUTE_MS,
        TZ_SHANGHAI,
    );
    assert!(has_bio_log(&fx_sc, "kind=auto_eat"));
    assert!(
        (wo.trust_state().value() - trust_before_self_care).abs() < 1e-5,
        "在线自主兜底不得增加 trust"
    );
    let fx_off = wo.handle(Event::CatchUp {
        elapsed_ms: 10 * DAY_MS,
    });
    assert!(has_bio_log(&fx_off, "reason=offline_decay"));
    assert!(wo.trust_state().value() < trust_before_self_care);
    assert!(wo.trust_state().value() >= 80.0 * 0.60 - 1e-4);

    // 5. Snapshot 持久化与 restore 清洗。
    let mut bad = wo.snapshot();
    bad.trust = f32::NAN;
    bad.peak_trust = 999.0;
    bad.play_habits = PlayHabits {
        yarn_ball: 5.0,
        peek_box: -2.0,
        sunbath: f32::NAN,
        cozy_nest: 1.2,
        scratch_break: 0.7,
    };
    bad.owner_peak_hour_offset = 12.0;
    wo.restore(bad);
    let clean = wo.snapshot();
    assert!((0.0..=100.0).contains(&clean.trust));
    assert!((clean.trust..=100.0).contains(&clean.peak_trust));
    assert!(
        clean
            .play_habits
            .weights()
            .iter()
            .all(|w| (PLAY_HABIT_MIN..=PLAY_HABIT_MAX).contains(w))
    );
    assert!(
        (OWNER_PEAK_OFFSET_MIN_HOURS..=OWNER_PEAK_OFFSET_MAX_HOURS)
            .contains(&clean.owner_peak_hour_offset)
    );
}

#[test]
fn play_habits_differentiate_over_30_days_within_bounds() {
    let mut w_toy = new_world(0x2B00_0020);
    let mut w_calm = new_world(0x2B00_0020);
    w_calm.handle(Event::PlaceNest(Some(600)));
    let mut saw_habit_log = false;

    for day in 0..30u64 {
        let base_mono = 10_000 + day * DAY_MS;
        w_toy.handle(Event::Tick {
            now: MonoMs(base_mono),
        });
        let fx_y = w_toy.handle(Event::YarnBall(YarnCommand::Spawn));
        if has_bio_log(&fx_y, "event=habit_update") {
            saw_habit_log = true;
        }
        w_toy.handle(Event::YarnBall(YarnCommand::Stop));
        let _ = w_toy.handle(Event::PeekBox(PeekBoxCommand::Start));
        let _ = w_toy.handle(Event::PeekBox(PeekBoxCommand::Stop));

        w_calm.handle(Event::Tick {
            now: MonoMs(base_mono),
        });
        let _ = w_calm.handle(Event::Sunbath);
        let _ = w_calm.handle(Event::StopEnvAct);
        let _ = w_calm.handle(Event::ScratchBreak);
        let _ = w_calm.handle(Event::StopEnvAct);
    }

    assert!(saw_habit_log, "陪玩互动应写入 event=habit_update 审计日志");
    let h_toy = w_toy.play_habits();
    let h_calm = w_calm.play_habits();
    for w in h_toy.weights().into_iter().chain(h_calm.weights()) {
        assert!(
            w.is_finite() && (PLAY_HABIT_MIN..=PLAY_HABIT_MAX).contains(&w),
            "PlayHabits 越界: {w}"
        );
    }
    assert!(
        h_toy.weight(PlayHabitKind::YarnBall) > h_calm.weight(PlayHabitKind::YarnBall) + 0.45,
        "玩具偏好应显著分化: toy={:.2}, calm={:.2}",
        h_toy.weight(PlayHabitKind::YarnBall),
        h_calm.weight(PlayHabitKind::YarnBall)
    );
    assert!(
        h_calm.weight(PlayHabitKind::Sunbath) > h_toy.weight(PlayHabitKind::Sunbath) + 0.45,
        "晒太阳偏好应显著分化: calm={:.2}, toy={:.2}",
        h_calm.weight(PlayHabitKind::Sunbath),
        h_toy.weight(PlayHabitKind::Sunbath)
    );
}

#[test]
fn circadian_tracker_converges_for_night_owl_and_early_bird_within_bounds() {
    let mut night = new_world(0x2B00_0030);
    let mut early = new_world(0x2B00_0031);
    let mut saw_circadian_log = false;

    // 连续 45 天：夜猫子在本地 22:00–23:30 活跃，早起型在本地 07:00–08:30 活跃。
    // BASE_UNIX_MS 是 UTC 00:00 = UTC+8 08:00；因此当日 UTC+8 的 H 点对应 BASE + (H - 8) 小时。
    for day in 0..45u64 {
        let day_base_utc_midnight = BASE_UNIX_MS + day * DAY_MS;
        let night_start = day_base_utc_midnight + 14 * HOUR_MS; // UTC+8 22:00
        let early_start = day_base_utc_midnight - HOUR_MS; // UTC+8 07:00

        for step in 0..3u64 {
            let m_off = step * 30 * MINUTE_MS;
            let mono = MonoMs(10_000 + day * DAY_MS + m_off);
            let fx_n = night.advance_bio_step(
                UnixMs(night_start + m_off),
                mono,
                30 * MINUTE_MS,
                TZ_SHANGHAI,
            );
            let fx_e = early.advance_bio_step(
                UnixMs(early_start + m_off),
                mono,
                30 * MINUTE_MS,
                TZ_SHANGHAI,
            );
            if has_bio_log(&fx_n, "event=circadian_update")
                || has_bio_log(&fx_e, "event=circadian_update")
            {
                saw_circadian_log = true;
            }
        }
    }

    assert!(
        saw_circadian_log,
        "跨日结算应写入 event=circadian_update 日志"
    );
    let night_off = night.circadian_tracker().offset_hours();
    let early_off = early.circadian_tracker().offset_hours();
    assert!(
        (OWNER_PEAK_OFFSET_MIN_HOURS..=OWNER_PEAK_OFFSET_MAX_HOURS).contains(&night_off)
            && (OWNER_PEAK_OFFSET_MIN_HOURS..=OWNER_PEAK_OFFSET_MAX_HOURS).contains(&early_off),
        "作息偏移必须严格落在 [-2.5, +2.5]：night={night_off:.2}, early={early_off:.2}"
    );
    assert!(
        night_off > 1.5,
        "夜猫子作息应正向收敛（> +1.5h）：night={night_off:.2}"
    );
    assert!(
        early_off < -1.5,
        "早起作息应负向收敛（< -1.5h）：early={early_off:.2}"
    );

    // 验证 effective_local_hour 注入行为层：本地 23:00 在夜猫子偏移下前移为 ~21:00（未进入深夜）。
    night.handle(Event::LocalHour { hour: 23 });
    assert_eq!(
        night.local_hour(),
        Some(night.circadian_tracker().effective_local_hour(23))
    );
    assert_ne!(night.local_hour(), Some(23));
}
