//! Batch 62 跨特性审计补充：计步器（自主计步、拖拽不计步、极端坐标无溢出）与快捷倒计时（启停、到期、5 类静默门控）。

use crate::{
    apps::Category,
    event::Event,
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    time::MonoMs,
    world::{Effect, World},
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

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 97,
        pid: 970,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

#[test]
fn pedometer_audit_ignores_drag_and_extreme_coords() {
    let mut w = make_world(2026_1011);
    let _ = w.request_walk(1, MonoMs(1_100));
    for i in 1..=20 {
        w.handle(Event::Tick {
            now: MonoMs(1_100 + i * 100),
        });
    }
    let after_walk = w.pedometer_snapshot();
    assert!(
        after_walk.distance_px_today > 0 && after_walk.steps_today > 0,
        "自主漫步应累计步数与里程: {after_walk:?}"
    );

    // 拖拽移动不应计入计步器。
    w.handle(Event::DragStart {
        pos: Point::new(w.pos.x + 80, w.pos.y + 80),
    });
    w.handle(Event::DragDelta { dx: 420, dy: 0 });
    w.handle(Event::Tick { now: MonoMs(3_200) });
    w.handle(Event::DragEnd);
    let after_drag = w.pedometer_snapshot();
    assert_eq!(
        after_drag.distance_px_today, after_walk.distance_px_today,
        "拖拽不应累计里程"
    );
    assert_eq!(
        after_drag.steps_today, after_walk.steps_today,
        "拖拽不应累计步数"
    );

    // 极端坐标差值不得溢出或 panic，且单拍瞬移上限会被过滤。
    let prev = Point::new(i32::MIN, 0);
    let next = Point::new(i32::MAX, 0);
    w.record_pedometer_move(prev, next);
    assert_eq!(
        w.pedometer_snapshot(),
        after_drag,
        "极端坐标瞬移应被安全过滤且无溢出"
    );
}

#[test]
fn quick_timer_audit_start_cancel_expiry_and_five_silence_gates() {
    // 启停与取消不应递增 completed_count。
    let mut w = make_world(2026_1012);
    w.handle(Event::StartQuickTimer {
        minutes: 1,
        label: "喝水".into(),
    });
    assert!(w.quick_timer_status(MonoMs(1_000)).active);
    w.handle(Event::CancelQuickTimer);
    let canceled = w.quick_timer_status(MonoMs(1_000));
    assert!(!canceled.active);
    assert_eq!(canceled.completed_count, 0);

    // 正常到期应弹气泡、发声并递增 completed_count。
    w.handle(Event::StartQuickTimer {
        minutes: 1,
        label: "歇眼".into(),
    });
    let normal_fx = w.handle(Event::Tick {
        now: MonoMs(61_000),
    });
    assert_eq!(w.quick_timer_status(MonoMs(61_000)).completed_count, 1);
    assert!(
        normal_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Speak { text, .. } if text == "歇眼")),
        "正常到期应发出 Effect::Speak: {normal_fx:?}"
    );
    assert!(
        normal_fx
            .iter()
            .any(|fx| matches!(fx, Effect::PlaySound { .. })),
        "正常到期应发出提醒音效: {normal_fx:?}"
    );

    // 5 类静默门控（全屏、密码框/捂眼、免打扰、开箱、离场）：到期静默完成，不弹气泡、不发声。
    type GateEntry<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [GateEntry<'_>; 5] = [
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(1_500),
            });
        }),
        ("do_not_disturb", &|w| {
            w.set_do_not_disturb(true);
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
    ];

    for (label, apply_gate) in gates {
        let mut gw = make_world(2026_1013);
        gw.handle(Event::StartQuickTimer {
            minutes: 1,
            label: "喝水".into(),
        });
        apply_gate(&mut gw);
        let fx = gw.handle(Event::Tick {
            now: MonoMs(61_000),
        });
        let st = gw.quick_timer_status(MonoMs(61_000));
        assert!(!st.active, "{label}: 到期后应结束计时");
        assert_eq!(
            st.completed_count, 1,
            "{label}: 静默完成应累计 completed_count"
        );
        assert!(
            !fx.iter().any(|e| matches!(
                e,
                Effect::Speak {
                    reason: crate::mind::Reason::Water,
                    ..
                }
            ) || matches!(e, Effect::Speak { text, .. } if text == "喝水")),
            "{label}: 静默门控下不应弹出倒计时提醒气泡: {fx:?}"
        );
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::PlaySound { .. })),
            "{label}: 静默门控下不应发声: {fx:?}"
        );
    }
}
