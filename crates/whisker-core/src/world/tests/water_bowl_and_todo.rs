//! `ID-68` 桌面小水碗 / 一起喝水打卡与 `ID-71` 今日便签全清庆贺及里程碑计数单元测试。

use crate::{
    apps::Category,
    event::{Event, PeerCat, PeerSkitKind, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    time::{MonoMs, UnixMs},
    world::{
        Effect, TODO_CLEAR_SPEAK_TEXT, WATER_BOWL_APPROACH_MS, WATER_BOWL_LAP_MS,
        WATER_BOWL_PRAISE_MS, WaterBowlPhase, World,
    },
};

fn make_world(seed: u64) -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, seed);
    w.set_wander(crate::behavior::WanderFrequency::Off);
    w.handle(Event::LocalHour { hour: 14 });
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 88,
        pid: 880,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

#[test]
fn water_bowl_full_lifecycle_and_milestones() {
    let mut w = make_world(2026_1020);
    w.handle(Event::Observe {
        now: UnixMs(1_700_000_000_000),
        mono: MonoMs(1_000),
        idle_ms: 0,
        offset_secs: 28_800,
    });
    assert!(!w.water_bowl_snapshot().active);
    assert!(w.can_drink_together());

    w.handle(Event::DrinkTogether);
    let s1 = w.water_bowl_snapshot();
    assert!(s1.active);
    assert_eq!(s1.phase, WaterBowlPhase::Approaching);
    assert_eq!(s1.drinks_today, 1);
    assert!(s1.streak_active);
    assert_eq!(w.milestone_snapshot().drink_checkins, 1);

    // 推进过 Approaching 进入 Lapping
    let mut now = 1_000u64;
    for _ in 0..4 {
        now += 200;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let s2 = w.water_bowl_snapshot();
    assert_eq!(s2.phase, WaterBowlPhase::Lapping);
    assert!(s2.ripple_phase >= 0.0 && s2.ripple_phase < 1.0);

    // 推进过 Lapping 进入 Praising 并触发补水夸赞
    let mut saw_speak = false;
    for _ in 0..14 {
        now += 200;
        let fx = w.handle(Event::Tick { now: MonoMs(now) });
        if fx.iter().any(|e| matches!(e, Effect::Speak { .. })) {
            saw_speak = true;
        }
    }
    assert!(saw_speak, "Lapping → Praising 应输出补水夸赞气泡");
    assert_eq!(w.water_bowl_snapshot().phase, WaterBowlPhase::Praising);

    // 推进过 Praising 干净收起，但今日次数与里程碑保持
    let end_steps = (WATER_BOWL_APPROACH_MS + WATER_BOWL_LAP_MS + WATER_BOWL_PRAISE_MS) / 200 + 2;
    for _ in 0..end_steps {
        now += 200;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let s_done = w.water_bowl_snapshot();
    assert!(!s_done.active);
    assert_eq!(s_done.phase, WaterBowlPhase::Hidden);
    assert_eq!(s_done.drinks_today, 1);
    assert_eq!(w.milestone_snapshot().drink_checkins, 1);

    // 跨自然日后 drinks_today 清零，但累计 drink_checkins 单调保留
    w.handle(Event::Observe {
        now: UnixMs(1_700_000_000_000 + 86_400_000),
        mono: MonoMs(now + 100),
        idle_ms: 0,
        offset_secs: 28_800,
    });
    assert_eq!(w.water_bowl_snapshot().drinks_today, 0);
    assert_eq!(w.milestone_snapshot().drink_checkins, 1);
}

#[test]
fn water_bowl_respects_silence_gates_and_exclusions() {
    type Gate<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [Gate<'_>; 6] = [
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(1_100),
            });
        }),
        ("do_not_disturb", &|w| {
            let _ = w.set_do_not_disturb(true);
        }),
        ("pomodoro_focus", &|w| {
            w.handle(Event::Pomodoro(PomodoroCommand::Start(
                PomodoroConfig::new(25, 5),
            )));
        }),
        ("onboard", &|w| {
            w.handle(Event::OnboardStart {
                act: OnboardAct::Package,
                replay: true,
                name: "团子".into(),
                now: MonoMs(1_100),
            });
        }),
        ("depart", &|w| {
            w.handle(Event::RequestQuit {
                reason: "test".into(),
                now: MonoMs(1_100),
            });
        }),
    ];
    for (label, apply) in gates {
        let mut w = make_world(2026_1021);
        apply(&mut w);
        assert!(!w.can_drink_together(), "{label}: 静默门控应禁止饮水打卡");
        w.handle(Event::DrinkTogether);
        assert!(!w.water_bowl_snapshot().active, "{label}: 不应启动水碗");
        assert_eq!(
            w.milestone_snapshot().drink_checkins,
            0,
            "{label}: 门控下不应累计喝水打卡"
        );
    }

    // 独占演出互斥：yarn / sunbath / scratch / nest / peer_skit 活跃时拒绝抢占
    let exclusives: [&dyn Fn(&mut World); 5] = [
        &|w| {
            w.handle(Event::YarnBall(YarnCommand::Spawn));
        },
        &|w| {
            w.handle(Event::Sunbath);
        },
        &|w| {
            w.handle(Event::ScratchBreak);
        },
        &|w| {
            w.handle(Event::PlaceNest(Some(800)));
            w.handle(Event::NapInNest);
        },
        &|w| {
            w.handle(Event::Peers(vec![PeerCat {
                id: "cat-2".into(),
                pos: Point::new(940, 880),
                head: Point::new(1_040, 940),
                facing_left: true,
                sleeping: false,
            }]));
            w.handle(Event::PeerSkit(PeerSkitKind::SyncSlowBlink));
        },
    ];
    for apply in exclusives {
        let mut w = make_world(2026_1022);
        apply(&mut w);
        w.handle(Event::Tick { now: MonoMs(1_100) });
        w.handle(Event::DrinkTogether);
        assert!(!w.water_bowl_snapshot().active, "独占演出活跃时不应抢占");
    }
}

#[test]
fn todo_all_cleared_celebrates_and_obeys_silence_gates() {
    let mut w = make_world(2026_1023);
    let fx = w.handle(Event::TodoAllCleared);
    assert_eq!(w.milestone_snapshot().todo_clears, 1);
    assert!(w.pawprints_visual_state(MonoMs(1_000)).active);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if text == TODO_CLEAR_SPEAK_TEXT))
    );

    // 专注期与退场中静默忽略，不打断也不自增里程碑
    let mut quiet = make_world(2026_1024);
    quiet.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(25, 5),
    )));
    let qfx = quiet.handle(Event::TodoAllCleared);
    assert!(qfx.is_empty());
    assert_eq!(quiet.milestone_snapshot().todo_clears, 0);
}

#[test]
fn reset_prop_anchors_recovers_extreme_and_zero_size_work_areas() {
    let mut w = make_world(2026_1030);
    // 模拟极端离屏猫窝锚点
    w.handle(Event::PlaceNest(Some(99_999)));
    let snap = w.reset_prop_anchors();
    assert!(snap.nest_anchor_x >= snap.work_area.x);
    assert!(snap.nest_anchor_x <= snap.work_area.x + snap.work_area.w);
    assert!(snap.water_bowl_anchor.x >= snap.work_area.x);
    assert!(snap.water_bowl_anchor.x < snap.nest_anchor_x);
    assert_eq!(w.water_bowl_anchor(), Some(snap.water_bowl_anchor));
    let wb = w.water_bowl_snapshot();
    assert!(wb.bowl_offset_px.0.is_finite() && wb.bowl_offset_px.1.is_finite());
    assert!(wb.ripple_phase.is_finite() && (0.0..=1.0).contains(&wb.ripple_phase));

    // 模拟零尺寸工作区：零 panic、零 NaN、锚点安全收敛
    let mut tiny = World::new(
        Point::new(0, 0),
        Point::new(200, 200),
        Rect::new(0, 0, 0, 0),
        2026_1031,
    );
    tiny.handle(Event::PlaceNest(Some(-5_000)));
    let tsnap = tiny.reset_prop_anchors();
    assert_eq!(tsnap.work_area, Rect::new(0, 0, 0, 0));
    assert_eq!(tsnap.nest_anchor_x, 0);
    assert_eq!(tsnap.water_bowl_anchor, Point::new(0, 0));
    let twb = tiny.water_bowl_snapshot();
    assert!(twb.bowl_offset_px.0.is_finite() && twb.bowl_offset_px.1.is_finite());
    assert!(twb.ripple_phase.is_finite());
}

#[test]
fn water_bowl_drinking_pose_lowers_head_and_laps_during_lapping() {
    use crate::pose::Prop;

    let mut w = make_world(2026_1032);
    w.handle(Event::DrinkTogether);
    assert_eq!(w.water_bowl_snapshot().phase, WaterBowlPhase::Approaching);

    // 推进到 Lapping 阶段，校验低头伏碗、吐舌轻舔且不重复画舞台水碗道具。
    let mut now = 1_000u64;
    for _ in 0..4 {
        now += 200;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    assert_eq!(w.water_bowl_snapshot().phase, WaterBowlPhase::Lapping);

    let mut max_tongue = 0.0f32;
    let mut max_head_dy = 0.0f32;
    for _ in 0..10 {
        now += 50;
        w.handle(Event::Tick { now: MonoMs(now) });
        let pose = w.pose(MonoMs(now));
        assert_eq!(
            pose.prop,
            Prop::None,
            "水碗由 scene 叠层绘制，不应重复画舞台碗"
        );
        max_tongue = max_tongue.max(pose.tongue_out);
        max_head_dy = max_head_dy.max(pose.head_dy);
        assert!(
            pose.head_tilt >= 18.0,
            "舔水阶段应明显低头，当前 {}",
            pose.head_tilt
        );
    }
    assert!(
        max_head_dy >= 14.0,
        "舔水阶段头部应下探至碗口，当前 {max_head_dy}"
    );
    assert!(
        max_tongue >= 0.4,
        "舔水阶段应有明显吐舌动作，当前 {max_tongue}"
    );
}
