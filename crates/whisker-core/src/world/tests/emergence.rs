//! 「性格 × 心情」智能涌现导演单元测试（R108）：长冷却防刷屏、性格/心情/时段/敲键偏好差异、全静默门控与原地演出锁协调。

use crate::{
    apps::Category,
    behavior::Behavior,
    event::{Event, PeekBoxCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    stats::{Needs, Personality},
    time::MonoMs,
    world::{
        EMERGENCE_COOLDOWN_MAX_MS, EMERGENCE_COOLDOWN_MIN_MS, EMERGENCE_KEY_BURST_THRESHOLD,
        EmergenceKind, World,
    },
};

fn make_world(seed: u64) -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(192, 288);
    let pos = Point::new(800, 1080 - 288);
    let mut w = World::new(pos, size, work, seed);
    w.set_wander(crate::behavior::WanderFrequency::Off);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 108,
        pid: 1080,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

/// 以 30 秒步长推进时间（每拍不超过 60s 上限），模拟日常平稳空闲流逝。
fn advance_minutes(w: &mut World, now: &mut u64, minutes: u64) {
    let steps = minutes * 2;
    for _ in 0..steps {
        *now += 30_000;
        w.handle(Event::Tick { now: MonoMs(*now) });
    }
}

#[test]
fn emergence_respects_long_cooldown_and_never_spams() {
    let mut w = make_world(2026_1081);
    w.personality = Personality {
        temperament: 92.0,
        affectionate: 80.0,
        curious: 95.0,
        ..Personality::default()
    };
    w.age_months = 6.0;
    w.affect
        .apply_impulse(crate::affect::AffectChannel::Joy, 0.9);

    let initial_cd = w.emergence_cooldown_ms();
    assert!(
        (EMERGENCE_COOLDOWN_MIN_MS..=EMERGENCE_COOLDOWN_MAX_MS).contains(&initial_cd),
        "初始冷却应在 18–30 分钟区间内: {initial_cd}"
    );

    // 前 17 分钟内绝不能提前涌现。
    let mut now = 1_000u64;
    advance_minutes(&mut w, &mut now, 17);
    assert_eq!(w.emergence_count(), 0, "18 分钟最小冷却内不应触发涌现");

    // 推进到 45 分钟，最多触发 1–2 次（长冷却防刷屏）。
    advance_minutes(&mut w, &mut now, 28);
    assert!(
        w.emergence_count() <= 2,
        "45 分钟内涌现次数不得刷屏: {}",
        w.emergence_count()
    );
    if w.emergence_count() > 0 {
        assert!(
            w.emergence_cooldown_ms() > 0,
            "涌现后应重新进入 18–30 分钟长冷却"
        );
    }
}

#[test]
fn emergence_preferences_differ_by_mood_personality_and_context() {
    // 1. 高顽皮 + 高好奇 + 精力充沛（非午后）：偏好毛线球或纸箱。
    let mut play_hits = 0u32;
    let mut tired_rest_hits = 0u32;
    let mut hungry_play_hits = 0u32;

    for seed in 1u64..=16 {
        // 精力充沛爱玩猫
        let mut w_play = make_world(2026_3000 + seed);
        w_play.personality = Personality {
            temperament: 94.0,
            affectionate: 82.0,
            curious: 96.0,
            ..Personality::default()
        };
        w_play.age_months = 6.0;
        w_play.handle(Event::LocalHour { hour: 10 });
        w_play
            .affect
            .apply_impulse(crate::affect::AffectChannel::Joy, 0.95);
        let mut t = 1_000u64;
        advance_minutes(&mut w_play, &mut t, 36);
        if matches!(
            w_play.emergence_last(),
            Some(EmergenceKind::YarnBall | EmergenceKind::PeekBox)
        ) {
            play_hits += 1;
        }

        // 困倦慵懒猫 + 午后 + 已放猫窝：偏好晒太阳或入窝蜷睡
        let mut w_lazy = make_world(2026_3000 + seed);
        w_lazy.personality = Personality {
            temperament: 18.0,
            affectionate: 50.0,
            curious: 20.0,
            ..Personality::default()
        };
        w_lazy.age_months = 150.0;
        w_lazy.stats.restore_needs(Needs {
            hunger: 25.0,
            thirst: 25.0,
            fatigue: 82.0,
            weight: 60.0,
            happiness: 65.0,
            health: 85.0,
            muscle: 30.0,
        });
        w_lazy.handle(Event::LocalHour { hour: 15 });
        w_lazy.handle(Event::PlaceNest(Some(800)));
        let mut t_lazy = 1_000u64;
        advance_minutes(&mut w_lazy, &mut t_lazy, 36);
        if matches!(
            w_lazy.emergence_last(),
            Some(EmergenceKind::Sunbath | EmergenceKind::CozyNest)
        ) {
            tired_rest_hits += 1;
        }

        // 饿了 + 情绪偏低：大幅压低玩耍涌现
        let mut w_hungry = make_world(2026_3000 + seed);
        w_hungry.personality = Personality {
            temperament: 90.0,
            affectionate: 80.0,
            curious: 90.0,
            ..Personality::default()
        };
        w_hungry.handle(Event::LocalHour { hour: 10 });
        w_hungry.stats.restore_needs(Needs {
            hunger: 92.0,
            thirst: 75.0,
            fatigue: 40.0,
            weight: 30.0,
            happiness: 12.0,
            health: 75.0,
            muscle: 35.0,
        });
        let mut t_h = 1_000u64;
        advance_minutes(&mut w_hungry, &mut t_h, 36);
        if matches!(
            w_hungry.emergence_last(),
            Some(EmergenceKind::YarnBall | EmergenceKind::PeekBox)
        ) {
            hungry_play_hits += 1;
        }
    }

    assert!(
        play_hits >= 10,
        "高顽皮+高好奇猫在 36 分钟平稳期内应多次自然涌现毛线球或纸箱: play_hits={play_hits}"
    );
    assert!(
        tired_rest_hits >= 10,
        "困倦/午后/有窝猫应明显偏好晒太阳或入窝蜷睡: tired_rest_hits={tired_rest_hits}"
    );
    assert!(
        hungry_play_hits < play_hits / 2,
        "饿了+低情绪应明显压低玩耍涌现: hungry_play_hits={hungry_play_hits} play_hits={play_hits}"
    );
}

#[test]
fn emergence_triggers_scratch_after_typing_burst_for_lively_cat() {
    let mut scratch_hits = 0u32;
    for seed in 1u64..=24 {
        let mut w = make_world(2026_4000 + seed);
        w.personality = Personality {
            temperament: 85.0,
            affectionate: 60.0,
            curious: 25.0,
            ..Personality::default()
        };
        w.age_months = 10.0;
        w.handle(Event::LocalHour { hour: 10 });
        let mut now = 1_000u64;
        // 先走完初始长冷却。
        advance_minutes(&mut w, &mut now, 30);
        if w.emergence_count() > 0 {
            continue;
        }
        for _ in 0..EMERGENCE_KEY_BURST_THRESHOLD + 4 {
            w.handle(Event::Key);
        }
        now += 30_000;
        w.handle(Event::Tick { now: MonoMs(now) });
        if w.emergence_last() == Some(EmergenceKind::ScratchBreak) {
            scratch_hits += 1;
        }
    }
    assert!(
        scratch_hits >= 3,
        "高频敲键后的活泼猫应能概率涌现猫抓板解压: scratch_hits={scratch_hits}"
    );
}

#[test]
fn emergence_blocked_by_all_quiet_privacy_and_stationary_lock_gates() {
    type Gate<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [Gate<'_>; 7] = [
        ("dnd", &|w| {
            w.set_do_not_disturb(true);
        }),
        ("pomodoro_quiet", &|w| {
            w.handle(Event::Pomodoro(PomodoroCommand::Start(
                PomodoroConfig::new(25, 5),
            )));
        }),
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(1_500),
            });
        }),
        ("sleep", &|w| {
            w.behavior.current = Behavior::Sleep;
        }),
        ("onboard", &|w| {
            w.handle(Event::OnboardStart {
                act: OnboardAct::Package,
                replay: true,
                name: "团子".into(),
                now: MonoMs(1_500),
            });
        }),
        ("stationary_lock_peek_box", &|w| {
            w.handle(Event::PeekBox(PeekBoxCommand::Start));
        }),
    ];

    for (label, apply_gate) in gates {
        let mut w = make_world(2026_1089);
        w.personality = Personality {
            temperament: 95.0,
            affectionate: 90.0,
            curious: 98.0,
            ..Personality::default()
        };
        w.affect
            .apply_impulse(crate::affect::AffectChannel::Joy, 0.95);
        apply_gate(&mut w);
        let mut now = 2_000u64;
        // 推进 35 分钟；若为原地演出锁则在每拍前维持锁定以测试绝不抢占。
        for _ in 0..70 {
            if label == "stationary_lock_peek_box" && !w.peek_box_active() {
                w.handle(Event::PeekBox(PeekBoxCommand::Start));
            }
            if label == "sleep" {
                w.behavior.current = Behavior::Sleep;
            }
            now += 30_000;
            w.handle(Event::Tick { now: MonoMs(now) });
        }
        assert_eq!(
            w.emergence_count(),
            0,
            "{label}: 静默/隐私/原地演出锁门控下绝不得触发智能涌现"
        );
    }
}
