//! 多猫同屏互动小剧场（ID-61）单元测试：距离门槛、三类小剧场、45 秒防刷屏冷却、自动触发、单猫玩法互斥与 6 大隐私安全门控。

use crate::{
    apps::Category,
    effect::Effect,
    event::{Event, PeekBoxCommand, PeerCat, PeerSkitKind, TreatKind, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    time::MonoMs,
    world::{
        PEER_SKIT_AUTO_IDLE_MS, PEER_SKIT_COOLDOWN_MS, PEER_SKIT_DURATION_MS, SoundCue, World,
    },
};

fn make_world(seed: u64) -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, seed);
    w.set_wander(crate::behavior::WanderFrequency::Off);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn peer_at(id: &str, x: i32, y: i32) -> PeerCat {
    PeerCat {
        id: id.into(),
        pos: Point::new(x, y),
        head: Point::new(x + 100, y + 60),
        facing_left: true,
        sleeping: false,
    }
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 61,
        pid: 610,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

fn advance_ticks(w: &mut World, now: &mut u64, total_ms: u64, step_ms: u64) {
    let mut remaining = total_ms;
    while remaining > 0 {
        let dt = remaining.min(step_ms);
        *now += dt;
        w.handle(Event::Tick { now: MonoMs(*now) });
        remaining -= dt;
    }
}

#[test]
fn peer_skit_requires_peer_within_260px_and_completes_after_duration() {
    let mut w = make_world(6101);
    let mut now = 1_000u64;
    // 距离 320px > 260px，应拒绝触发。
    w.handle(Event::Peers(vec![peer_at("cat-far", 1_120, 880)]));
    w.handle(Event::PeerSkit(PeerSkitKind::SyncSlowBlink));
    assert!(!w.peer_skit_active());

    // 距离 180px <= 260px，应正常触发并锁定同伴。
    w.handle(Event::Peers(vec![peer_at("cat-near", 980, 880)]));
    w.handle(Event::PeerSkit(PeerSkitKind::SyncSlowBlink));
    let s = w.peer_skit_status();
    assert!(s.active);
    assert_eq!(s.kind, Some(PeerSkitKind::SyncSlowBlink));
    assert_eq!(s.peer_id.as_deref(), Some("cat-near"));
    assert_eq!(s.completed_count, 1);

    // 推进超过单次演出时长后自然收尾。
    advance_ticks(&mut w, &mut now, PEER_SKIT_DURATION_MS + 200, 200);
    let done = w.peer_skit_status();
    assert!(!done.active);
    assert_eq!(done.completed_count, 1);
}

#[test]
fn peer_skit_kinds_emit_expected_audio_and_speech_and_respect_45s_cooldown() {
    let mut w = make_world(6102);
    let mut now = 1_000u64;
    w.handle(Event::Peers(vec![peer_at("cat-2", 950, 880)]));

    // 1. 蹭脸贴贴：呼噜声 + 活跃态。
    let fx1 = w.handle(Event::PeerSkit(PeerSkitKind::CheekNuzzle));
    assert!(w.peer_skit_active());
    assert!(fx1.iter().any(|e| matches!(
        e,
        Effect::PlaySound {
            cue: SoundCue::Purr,
            ..
        }
    )));

    // 演出结束后立即再次触发，应被 45 秒全局冷却拦截。
    advance_ticks(&mut w, &mut now, PEER_SKIT_DURATION_MS + 200, 200);
    assert!(!w.peer_skit_active());
    w.handle(Event::PeerSkit(PeerSkitKind::ShareYarn));
    assert!(!w.peer_skit_active(), "45 秒冷却期内不应再次触发");

    // 2. 冷却满 45 秒后，共享毛线球可正常触发并发出轻快 Chirp + 台词。
    now += PEER_SKIT_COOLDOWN_MS + 100;
    w.handle(Event::Tick { now: MonoMs(now) });
    let fx2 = w.handle(Event::PeerSkit(PeerSkitKind::ShareYarn));
    assert!(w.peer_skit_active());
    assert_eq!(w.peer_skit_status().kind, Some(PeerSkitKind::ShareYarn));
    assert!(fx2.iter().any(|e| matches!(
        e,
        Effect::PlaySound {
            cue: SoundCue::Chirp,
            ..
        }
    )));
    assert!(fx2.iter().any(|e| matches!(e, Effect::Speak { .. })));
}

#[test]
fn peer_skit_auto_triggers_when_idle_near_peer() {
    let mut w = make_world(6103);
    w.handle(Event::Peers(vec![peer_at("cat-auto", 940, 880)]));
    let mut now = 1_000u64;
    let steps = (PEER_SKIT_AUTO_IDLE_MS / 200) + 2;
    for _ in 0..steps {
        now += 200;
        w.handle(Event::Tick { now: MonoMs(now) });
        if w.peer_skit_active() {
            break;
        }
    }
    assert!(
        w.peer_skit_active(),
        "同伴在 260px 内空闲足够久应自动触发小剧场"
    );
    assert_eq!(w.peer_skit_status().peer_id.as_deref(), Some("cat-auto"));
}

#[test]
fn peer_skit_is_mutually_exclusive_with_single_cat_activities() {
    let starters: [&dyn Fn(&mut World); 6] = [
        &|w| {
            w.handle(Event::LaserMode(true));
        },
        &|w| {
            w.handle(Event::PeekBox(PeekBoxCommand::Start));
        },
        &|w| {
            w.handle(Event::FeedTreat(TreatKind::Fish));
        },
        &|w| {
            w.handle(Event::YarnBall(YarnCommand::Spawn));
        },
        &|w| {
            w.handle(Event::ScratchBreak);
        },
        &|w| {
            w.handle(Event::PlaceNest(Some(800)));
            w.handle(Event::NapInNest);
        },
    ];

    for (idx, start_other) in starters.iter().enumerate() {
        let mut w = make_world(6110 + idx as u64);
        w.handle(Event::Peers(vec![peer_at("cat-2", 950, 880)]));
        w.handle(Event::PeerSkit(PeerSkitKind::SyncSlowBlink));
        assert!(w.peer_skit_active());

        // 启动单猫玩法时必须立刻退出小剧场。
        start_other(&mut w);
        assert!(
            !w.peer_skit_active(),
            "单猫玩法 #{idx} 启动时应安全退出多猫小剧场"
        );

        // 单猫玩法活跃期间尝试再次触发小剧场应被拒绝。
        w.handle(Event::PeerSkit(PeerSkitKind::CheekNuzzle));
        assert!(
            !w.peer_skit_active(),
            "单猫玩法 #{idx} 活跃期间不应触发多猫小剧场"
        );
    }
}

#[test]
fn peer_skit_silences_immediately_under_all_privacy_and_safety_gates() {
    type Gate<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [Gate<'_>; 6] = [
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(1_500),
            });
        }),
        ("onboard", &|w| {
            w.handle(Event::OnboardStart {
                act: OnboardAct::Package,
                replay: true,
                name: "团子".into(),
                now: MonoMs(1_500),
            });
        }),
        ("depart", &|w| {
            w.handle(Event::RequestQuit {
                reason: "test".into(),
                now: MonoMs(1_500),
            });
        }),
        ("do_not_disturb", &|w| {
            w.set_do_not_disturb(true);
        }),
        ("drag_held", &|w| {
            w.handle(Event::DragStart {
                pos: Point::new(900, 980),
            });
        }),
    ];

    for (label, apply_gate) in gates {
        let mut w = make_world(6120);
        w.handle(Event::Peers(vec![peer_at("cat-2", 950, 880)]));
        w.handle(Event::PeerSkit(PeerSkitKind::CheekNuzzle));
        assert!(w.peer_skit_active());

        apply_gate(&mut w);
        assert!(
            !w.peer_skit_status().active,
            "{label}: peer_skit_status 应立即静默"
        );
        assert!(
            !w.peer_skit_active(),
            "{label}: peer_skit_active 应立即为 false"
        );
    }
}
