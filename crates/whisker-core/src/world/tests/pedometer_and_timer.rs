//! ID-64 每日猫步计步器与窗顶跳跃里程碑、ID-65 快捷喝水歇眼倒计时确定性单元测试。

use crate::{
    apps::Category,
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    time::{MonoMs, UnixMs},
    world::{
        QUICK_TIMER_DEFAULT_LABEL, QUICK_TIMER_MAX_LABEL_CHARS, QUICK_TIMER_MAX_MINUTES,
        QUICK_TIMER_MIN_MINUTES, SoundCue, World,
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

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 65,
        pid: 650,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

fn platform_window() -> WindowInfo {
    WindowInfo {
        id: 64,
        pid: 640,
        app: "code.exe".into(),
        title: "Editor".into(),
        category: Category::Other,
        rect: Rect::new(1_020, 860, 320, 200),
        fullscreen: false,
        minimized: false,
    }
}

#[test]
fn pedometer_counts_autonomous_walk_ignores_drag_and_handles_extreme_coords() {
    let mut w = make_world(6401);
    assert_eq!(w.pedometer_snapshot().steps_today, 0);

    // 1. 拖拽拎起横移 300px 与松手下落都不应计步。
    let mut now = 1_000u64;
    w.handle(Event::DragStart {
        pos: Point::new(900, 980),
    });
    w.handle(Event::DragDelta { dx: 300, dy: -80 });
    w.handle(Event::DragEnd);
    for _ in 0..20 {
        now += 50;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    assert_eq!(w.pedometer_snapshot().steps_today, 0);
    assert_eq!(w.pedometer_snapshot().distance_px_today, 0);

    // 2. 自主漫步水平位移应按真实距离累计步数与里程。
    assert!(w.request_walk(1, MonoMs(now)).is_ok());
    for _ in 0..30 {
        now += 60;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let after_walk = w.pedometer_snapshot();
    assert!(
        after_walk.distance_px_today >= 40,
        "自主漫步后应累计水平位移: {after_walk:?}"
    );
    assert!(
        after_walk.steps_today >= 2,
        "自主漫步后应累计猫步数: {after_walk:?}"
    );

    // 3. 极端坐标瞬移不溢出、不增加虚假步数。
    w.record_pedometer_move(Point::new(i32::MIN, 0), Point::new(i32::MAX, 0));
    assert_eq!(w.pedometer_snapshot(), after_walk);
}

#[test]
fn pedometer_counts_window_jumps_and_resets_across_local_day_safely() {
    let mut w = make_world(6402);
    let day1 = UnixMs(1_766_188_800_000); // 2025-12-20 00:00:00 UTC
    let day2 = UnixMs(day1.0 + 86_400_000);
    let prev_day = UnixMs(day1.0 - 86_400_000);

    w.handle(Event::Observe {
        now: day1,
        mono: MonoMs(1_000),
        idle_ms: 0,
        offset_secs: 28_800,
    });

    // 摆放一块可跳上的低矮窗口并发起跳跃。
    w.handle(Event::Windows(vec![platform_window()]));
    w.handle(Event::Tick { now: MonoMs(1_100) });
    let jumped = w.request_jump(Some(64), MonoMs(1_200)).is_ok();
    assert!(jumped, "应允许向目标窗顶发起跳跃");

    let mut now = 1_200u64;
    for _ in 0..80 {
        now += 25;
        w.handle(Event::Tick { now: MonoMs(now) });
        if w.pedometer_snapshot().window_jumps_today >= 1 {
            break;
        }
    }
    let before_rollover = w.pedometer_snapshot();
    assert!(
        before_rollover.window_jumps_today >= 1,
        "成功跳上窗顶后应递增 window_jumps_today: {before_rollover:?}"
    );

    // 墙钟倒退到前一天：保持单调不清零、不崩溃。
    w.handle(Event::Observe {
        now: prev_day,
        mono: MonoMs(now + 100),
        idle_ms: 0,
        offset_secs: 28_800,
    });
    assert_eq!(
        w.pedometer_snapshot().window_jumps_today,
        before_rollover.window_jumps_today
    );

    // 跨本地自然日：自动翻篇清零。
    w.handle(Event::Observe {
        now: day2,
        mono: MonoMs(now + 200),
        idle_ms: 0,
        offset_secs: 28_800,
    });
    let after_rollover = w.pedometer_snapshot();
    assert_eq!(after_rollover.steps_today, 0);
    assert_eq!(after_rollover.window_jumps_today, 0);
    assert_eq!(after_rollover.distance_px_today, 0);
}

#[test]
fn quick_timer_clamps_inputs_cancels_and_fires_gentle_reminder() {
    let mut w = make_world(6501);

    // 1. 分钟数下限钳位 + 空文案默认兜底。
    w.handle(Event::StartQuickTimer {
        minutes: 0,
        label: "   \n\t ".into(),
    });
    let s1 = w.quick_timer_status(MonoMs(1_000));
    assert!(s1.active);
    assert_eq!(s1.total_ms, u64::from(QUICK_TIMER_MIN_MINUTES) * 60_000);
    assert_eq!(s1.label, QUICK_TIMER_DEFAULT_LABEL);

    // 2. 分钟数上限钳位 + 超长文案裁剪。
    let long_label = "喝".repeat(QUICK_TIMER_MAX_LABEL_CHARS + 10);
    w.handle(Event::StartQuickTimer {
        minutes: 999,
        label: long_label,
    });
    let s2 = w.quick_timer_status(MonoMs(1_000));
    assert_eq!(s2.total_ms, u64::from(QUICK_TIMER_MAX_MINUTES) * 60_000);
    assert_eq!(s2.label.chars().count(), QUICK_TIMER_MAX_LABEL_CHARS);

    // 3. 取消倒计时。
    w.handle(Event::CancelQuickTimer);
    assert!(!w.quick_timer_status(MonoMs(1_000)).active);

    // 4. 正常到期触发温和提醒气泡、Chirp 音效与完成计数。
    w.handle(Event::StartQuickTimer {
        minutes: 1,
        label: "起身喝口水".into(),
    });
    let fx = w.handle(Event::Tick {
        now: MonoMs(61_000),
    });
    let done = w.quick_timer_status(MonoMs(61_000));
    assert!(!done.active);
    assert_eq!(done.completed_count, 1);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Speak { text, .. } if text == "起身喝口水"
    )));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::PlaySound {
            cue: SoundCue::Chirp,
            ..
        }
    )));
    assert_eq!(
        w.speech_bubble(MonoMs(61_000)).map(|(t, _)| t),
        Some("起身喝口水")
    );
}

#[test]
fn quick_timer_finishes_silently_under_all_five_silence_gates() {
    type Gate<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [Gate<'_>; 5] = [
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(2_000),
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
                now: MonoMs(2_000),
            });
        }),
        ("depart", &|w| {
            w.handle(Event::RequestQuit {
                reason: "quiet".into(),
                now: MonoMs(2_000),
            });
        }),
    ];

    for (label, apply_gate) in gates {
        let mut w = make_world(6510);
        w.handle(Event::StartQuickTimer {
            minutes: 1,
            label: "喝水提醒".into(),
        });
        apply_gate(&mut w);
        let fx = w.handle(Event::Tick {
            now: MonoMs(61_000),
        });
        let st = w.quick_timer_status(MonoMs(61_000));
        if label != "depart" {
            assert!(!st.active, "{label}: 到期后应安静收尾");
            assert_eq!(st.completed_count, 1, "{label}: 完成计数应递增");
        }
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Speak { .. })),
            "{label}: 静默门控下不应发出 Speak"
        );
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::PlaySound { .. })),
            "{label}: 静默门控下不应发出 PlaySound"
        );
    }
}
