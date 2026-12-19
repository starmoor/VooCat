//! ID-59 踩踩肉垫印与 ID-57 桌面猫窝小基地状态机的确定性单元测试。

use crate::{
    apps::Category,
    event::{Event, PeekBoxCommand, TreatKind, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    pose::BodyMode,
    stage_prop::PropKind,
    stats::Action,
    time::MonoMs,
    world::{NEST_AUTO_IDLE_MS, PAWPRINTS_DURATION_MS, World},
};

fn test_world() -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, 2026_0980);
    w.set_wander(crate::behavior::WanderFrequency::Off);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 98,
        pid: 980,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

#[test]
fn pawprints_progress_advances_smoothly_and_auto_ends() {
    let mut w = test_world();
    let s0 = w.pawprints_visual_state(MonoMs(1_000));
    assert!(!s0.active);
    assert_eq!(s0.progress, 0.0);

    w.handle(Event::Pawprints);
    let s1 = w.pawprints_visual_state(MonoMs(1_000));
    assert!(s1.active);
    assert!(s1.warm_pink);
    assert!((0.0..=1.0).contains(&s1.progress));

    let mut t = 1_000u64;
    for _ in 0..6 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let s2 = w.pawprints_visual_state(MonoMs(t));
    assert!(s2.active);
    assert!(
        s2.progress > 0.2 && s2.progress < 0.35,
        "600ms 时 progress 应约为 0.25，实际 {}",
        s2.progress
    );

    // 推进超过 PAWPRINTS_DURATION_MS 后自动结束。
    for _ in 0..25 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let s_end = w.pawprints_visual_state(MonoMs(t));
    assert!(
        !s_end.active,
        "超过 {PAWPRINTS_DURATION_MS}ms 后肉垫印应自动结束"
    );
    assert_eq!(s_end.progress, 0.0);
}

#[test]
fn pawprints_respects_all_privacy_and_safety_gates() {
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
                reason: "audit".into(),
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
        let mut w = test_world();
        w.handle(Event::Pawprints);
        assert!(w.pawprints_visual_state(MonoMs(1_000)).active);

        apply_gate(&mut w);
        let s = w.pawprints_visual_state(MonoMs(1_500));
        assert!(!s.active, "{label}: 命中门控时肉垫印 getter 应即时静默");
        assert_eq!(s.progress, 0.0, "{label}: 静默时 progress 应为 0.0");

        w.handle(Event::Tick { now: MonoMs(1_600) });
        assert!(
            !w.pawprints_visual_state(MonoMs(1_600)).active,
            "{label}: tick 后肉垫印应保持静默"
        );
    }

    // 高兴互动低频自然触发一次，冷却期内不重复触发。
    let mut w_auto = test_world();
    w_auto.handle(Event::Action(Action::Pet));
    assert!(w_auto.pawprints_visual_state(MonoMs(1_000)).active);
    assert_eq!(w_auto.pawprints_trigger_count(), 1);
}

#[test]
fn nest_place_nap_auto_return_mutual_exclusion_and_remove() {
    let mut w = test_world();
    assert!(!w.nest_status().placed);

    // 1. 在当前猫附近摆放猫窝并触发 NapInNest，立即入窝蜷睡并挂载 PropKind::Nest。
    w.handle(Event::PlaceNest(Some(810)));
    let st = w.nest_status();
    assert!(st.placed);
    assert_eq!(st.anchor_x, 810);
    assert!(!st.occupied);

    w.handle(Event::NapInNest);
    let mut t = 1_000u64;
    for _ in 0..20 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let occupied = w.nest_status();
    assert!(occupied.placed && occupied.occupied);
    assert!(occupied.cozy_progress > 0.8);
    assert_eq!(w.pose(MonoMs(t)).mode, BodyMode::Lie);
    assert_eq!(
        w.rig_pose(MonoMs(t)).stage_prop.map(|sp| sp.kind),
        Some(PropKind::Nest)
    );

    // 2. 启动激光/纸箱/投喂/毛线球/猫抓板时优雅起身离窝，但保留已摆放的猫窝锚点。
    w.handle(Event::LaserMode(true));
    assert!(w.nest_status().placed);
    assert!(!w.nest_status().occupied);
    w.handle(Event::LaserMode(false));

    w.handle(Event::NapInNest);
    assert!(w.nest_status().occupied);
    w.handle(Event::PeekBox(PeekBoxCommand::Start));
    assert!(w.nest_status().placed && !w.nest_status().occupied);
    w.handle(Event::PeekBox(PeekBoxCommand::Stop));

    w.handle(Event::NapInNest);
    w.handle(Event::FeedTreat(TreatKind::Fish));
    assert!(w.nest_status().placed && !w.nest_status().occupied);
    for _ in 0..50 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
    }

    w.handle(Event::NapInNest);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    assert!(w.nest_status().placed && !w.nest_status().occupied);
    w.handle(Event::YarnBall(YarnCommand::Stop));

    w.handle(Event::NapInNest);
    w.handle(Event::ScratchBreak);
    assert!(w.nest_status().placed && !w.nest_status().occupied);
    w.handle(Event::StopEnvAct);

    // 3. 全屏/密码框时即时隐藏猫窝视觉，解除后猫窝锚点仍在。
    w.handle(Event::Windows(vec![fullscreen_window()]));
    assert!(!w.nest_status().placed);
    assert!(!w.nest_status().occupied);
    w.handle(Event::Windows(vec![]));
    assert!(w.nest_status().placed);

    // 4. 番茄钟静默专注期闲置达到 NEST_AUTO_IDLE_MS 后自动归巢蜷睡。
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(25, 5),
    )));
    for _ in 0..((NEST_AUTO_IDLE_MS / 100) + 10) {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.nest_status().occupied {
            break;
        }
    }
    assert!(w.nest_status().occupied, "番茄钟专注期闲置后应自动归巢蜷睡");

    // 5. RemoveNest 彻底收回猫窝。
    w.handle(Event::RemoveNest);
    assert!(!w.nest_status().placed);
    assert!(!w.nest_status().occupied);
}
