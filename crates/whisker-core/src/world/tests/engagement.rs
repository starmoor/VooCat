//! 「心情 × 性格」概率互动大脑、自然鼠标逗猫响应分布、静默门控与窗口内有界毛线球物理单元测试（ID-85）。

use crate::{
    affect::AffectChannel,
    apps::Category,
    behavior::Behavior,
    event::{Event, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    stats::Personality,
    time::MonoMs,
    world::{
        HAND_PLAY_COOLDOWN_MS, HAND_PLAY_IDLE_FALLBACK_MS, HandPlayReaction, World,
        YARN_LOCAL_MAX_X, YARN_LOCAL_MIN_X,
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
        id: 107,
        pid: 1070,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

/// 在猫前方 120px 附近模拟小幅往复晃动光标。
fn wiggle_cursor_in_front(w: &mut World, base_t: &mut u64) {
    let head = w.head_center();
    let offsets = [100, 145, 95, 150, 105];
    for dx in offsets {
        *base_t += 80;
        w.handle(Event::Cursor {
            pos: Point::new(head.x + dx, head.y),
            on_body: false,
        });
        w.handle(Event::Tick {
            now: MonoMs(*base_t),
        });
    }
}

#[test]
fn engagement_snapshot_reflects_mood_and_personality_and_stays_clamped() {
    let mut happy_curious = make_world(2026_1070);
    happy_curious.personality = Personality {
        temperament: 85.0,
        affectionate: 85.0,
        curious: 92.0,
        ..Personality::default()
    };
    happy_curious.age_months = 8.0;
    happy_curious.affect.apply_impulse(AffectChannel::Joy, 0.9);
    let hi = happy_curious.engagement_snapshot();

    let mut tired_aloof = make_world(2026_1070);
    tired_aloof.personality = Personality {
        temperament: 15.0,
        affectionate: 15.0,
        curious: 12.0,
        ..Personality::default()
    };
    tired_aloof.age_months = 180.0;
    tired_aloof.stats.restore_needs(crate::stats::Needs {
        hunger: 92.0,
        thirst: 80.0,
        fatigue: 95.0,
        weight: 85.0,
        happiness: 12.0,
        health: 40.0,
        muscle: 20.0,
    });
    tired_aloof.affect.apply_impulse(AffectChannel::Anger, 0.7);
    let lo = tired_aloof.engagement_snapshot();

    for v in [
        hi.engagement_willingness,
        hi.playfulness,
        hi.mood_score,
        lo.engagement_willingness,
        lo.playfulness,
        lo.mood_score,
    ] {
        assert!(v.is_finite() && (0.0..=1.0).contains(&v), "快照值越界: {v}");
    }
    assert!(
        hi.engagement_willingness > lo.engagement_willingness + 0.35,
        "高开心+高好奇应显著高于疲倦饥饿高冷: hi={} lo={}",
        hi.engagement_willingness,
        lo.engagement_willingness
    );
    assert!(
        hi.playfulness > lo.playfulness + 0.35,
        "顽皮度应随心情与性格明显拉开差距: hi={} lo={}",
        hi.playfulness,
        lo.playfulness
    );
}

#[test]
fn hand_play_probabilistic_response_varies_by_mood_and_personality_and_falls_back() {
    let mut hi_swipes = 0u32;
    let mut hi_watches = 0u32;
    let mut hi_ignores = 0u32;
    let mut lo_active = 0u32;

    for seed in 1u64..=40 {
        let mut w_hi = make_world(2026_2000 + seed);
        w_hi.personality = Personality {
            temperament: 90.0,
            affectionate: 80.0,
            curious: 95.0,
            ..Personality::default()
        };
        w_hi.age_months = 6.0;
        w_hi.affect.apply_impulse(AffectChannel::Joy, 0.95);
        let mut t = 1_000u64;
        wiggle_cursor_in_front(&mut w_hi, &mut t);
        match w_hi.engagement_snapshot().hand_play_reaction {
            HandPlayReaction::PawSwipe => hi_swipes += 1,
            HandPlayReaction::TiltWatch => hi_watches += 1,
            HandPlayReaction::Ignore => hi_ignores += 1,
            HandPlayReaction::None => {}
        }

        let mut w_lo = make_world(2026_2000 + seed);
        w_lo.personality = Personality {
            temperament: 10.0,
            affectionate: 10.0,
            curious: 8.0,
            ..Personality::default()
        };
        w_lo.age_months = 180.0;
        w_lo.stats.restore_needs(crate::stats::Needs {
            hunger: 95.0,
            thirst: 80.0,
            fatigue: 95.0,
            weight: 85.0,
            happiness: 10.0,
            health: 40.0,
            muscle: 20.0,
        });
        let mut t_lo = 1_000u64;
        wiggle_cursor_in_front(&mut w_lo, &mut t_lo);
        if w_lo.engagement_snapshot().hand_play_active {
            lo_active += 1;
        }
    }

    // 高意愿应明显更常抬爪/盯手，但并非 100% 机械全中（存在真猫般的随机性）。
    assert!(
        hi_swipes >= 8 && (hi_swipes + hi_watches) >= 20,
        "高开心+高好奇应频繁触发抬爪/盯手: swipes={hi_swipes} watches={hi_watches} ignores={hi_ignores}"
    );
    assert!(
        hi_ignores >= 1 || hi_watches >= 1,
        "自然鼠标逗猫不应 100% 机械单一反应"
    );
    assert!(
        lo_active < (hi_swipes + hi_watches) / 3,
        "低意愿/疲倦/饿了应远低于高意愿触发率: lo_active={lo_active} hi_active={}",
        hi_swipes + hi_watches
    );

    // 验证光标静止/移开超过 2.5s 后自动丝滑回落，且冷却期内不会立刻重触。
    let mut w = make_world(2026_2001);
    w.personality = Personality {
        temperament: 92.0,
        affectionate: 85.0,
        curious: 96.0,
        ..Personality::default()
    };
    w.age_months = 6.0;
    w.affect.apply_impulse(AffectChannel::Joy, 0.95);
    let mut t = 1_000u64;
    for _ in 0..8 {
        wiggle_cursor_in_front(&mut w, &mut t);
        if w.engagement_snapshot().hand_play_active {
            break;
        }
        t += HAND_PLAY_COOLDOWN_MS + 1_000;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!(
        w.engagement_snapshot().hand_play_active,
        "应成功进入一次鼠标逗猫响应"
    );
    // 移开光标超过 2.5s 应自动回落。
    w.handle(Event::Cursor {
        pos: Point::new(10, 10),
        on_body: false,
    });
    for _ in 0..15 {
        t += 200;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!(
        !w.engagement_snapshot().hand_play_active,
        "光标移开超过 {HAND_PLAY_IDLE_FALLBACK_MS}ms 后应自动回落"
    );
}

#[test]
fn hand_play_respects_all_privacy_dnd_quiet_and_sleep_gates() {
    type Gate<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [Gate<'_>; 6] = [
        ("dnd", &|w| {
            w.set_do_not_disturb(true);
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
        ("pomodoro_quiet", &|w| {
            w.handle(Event::Pomodoro(PomodoroCommand::Start(
                PomodoroConfig::new(25, 5),
            )));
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
    ];

    for (label, apply_gate) in gates {
        let mut w = make_world(2026_1075);
        w.personality = Personality {
            temperament: 95.0,
            affectionate: 90.0,
            curious: 98.0,
            ..Personality::default()
        };
        w.affect.apply_impulse(AffectChannel::Joy, 0.95);
        apply_gate(&mut w);
        let mut t = 2_000u64;
        wiggle_cursor_in_front(&mut w, &mut t);
        let snap = w.engagement_snapshot();
        assert!(
            !snap.hand_play_active && snap.hand_play_reaction == HandPlayReaction::None,
            "{label}: 静默/隐私门控期间不得触发自然鼠标逗猫"
        );
    }
}

#[test]
fn yarn_ball_stays_strictly_inside_cat_window_safe_bounds_across_dpi() {
    for (scale, win_pos) in [
        (1.0f32, Point::new(0, 792)),
        (1.5f32, Point::new(1200, 648)),
    ] {
        let work = Rect::new(0, 0, 2560, 1440);
        let size = Point::new((192.0 * scale) as i32, (288.0 * scale) as i32);
        let mut w = World::new(win_pos, size, work, 2026_1079);
        w.handle(Event::Layout {
            size,
            work,
            areas: vec![work],
            head_offset: Point::new(size.x / 2, size.y / 3),
            scale,
        });
        w.handle(Event::Tick { now: MonoMs(1_000) });
        w.handle(Event::YarnBall(YarnCommand::Spawn));
        w.handle(Event::YarnBall(YarnCommand::Flick { vx: 640.0 }));

        let mut t = 1_000u64;
        let mut saw_bounce = false;
        for _ in 0..80 {
            t += 50;
            w.handle(Event::Tick { now: MonoMs(t) });
            if let Some(s) = w.yarn_visual_state() {
                let win_left = w.pos.x as f32 / scale;
                let local_x = s.x - win_left;
                assert!(
                    (YARN_LOCAL_MIN_X - 0.01..=YARN_LOCAL_MAX_X + 0.01).contains(&local_x),
                    "DPI={scale}: 毛线球相对窗口 X 越界: local_x={local_x} (允许 {YARN_LOCAL_MIN_X}..={YARN_LOCAL_MAX_X})"
                );
                if s.bounce_count > 0 {
                    saw_bounce = true;
                }
            }
        }
        assert!(
            saw_bounce,
            "DPI={scale}: 高速拨动毛线球应在窗口安全边界内触发柔和反弹"
        );
    }
}
