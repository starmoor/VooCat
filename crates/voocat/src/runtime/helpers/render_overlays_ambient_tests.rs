//! 动作强绑定头顶氛围粒子、毛线球安全区夹紧与激光红点退场的实机叠层回归单测（R113）。

use super::*;
use whisker_core::{
    event::{Event, TreatKind},
    stats::Action,
};

fn test_world(seed: u64) -> World {
    World::new(
        Point::new(0, 0),
        Point::new(192, 288),
        Rect::new(0, 0, 1280, 800),
        seed,
    )
}

#[test]
fn idle_and_walk_suppress_morning_glow_night_moon_and_persistent_happy_hearts() {
    let mut world = test_world(91);
    let now = MonoMs(10_000);
    world.handle(Event::Tick { now });
    assert_eq!(world.behavior(), Behavior::Idle);

    // 清晨 07:00：内核推导 MorningGlow，但实机叠层严格返回 None
    world.handle(Event::LocalHour { hour: 7 });
    assert_eq!(
        world.ambient_mood_state(now).map(|s| s.kind),
        Some(AmbientMoodKind::MorningGlow)
    );
    assert!(ambient_overlay_from_world(&world, now).is_none());

    // 深夜 23:00：内核推导 NightMoon，但实机叠层严格返回 None
    world.handle(Event::LocalHour { hour: 23 });
    assert_eq!(
        world.ambient_mood_state(now).map(|s| s.kind),
        Some(AmbientMoodKind::NightMoon)
    );
    assert!(ambient_overlay_from_world(&world, now).is_none());

    // 高愉悦 Idle：反复普通照顾推高心情使内核推导 HappyHearts，但无明确互动窗口时实机仍返回 None
    world.handle(Event::LocalHour { hour: 14 });
    for _ in 0..4 {
        world.handle(Event::Action(Action::Pet));
    }
    assert_eq!(
        world.ambient_mood_state(now).map(|s| s.kind),
        Some(AmbientMoodKind::HappyHearts)
    );
    assert!(ambient_overlay_from_world(&world, now).is_none());

    // Walk 行走态同样严禁常驻头顶符号
    assert!(world.request_walk(1, now).is_ok());
    assert_eq!(world.behavior(), Behavior::Walk);
    assert!(ambient_overlay_from_world(&world, now).is_none());
}

fn step_ticks(world: &mut World, now: &mut MonoMs, total_ms: u64, step_ms: u64) {
    let mut left = total_ms;
    while left > 0 {
        let dt = left.min(step_ms);
        *now = MonoMs(now.0 + dt);
        world.handle(Event::Tick { now: *now });
        left -= dt;
    }
}

#[test]
fn sleep_shows_zzz_and_silent_gates_return_none() {
    let mut world = test_world(97);
    let now = MonoMs(12_000);
    world.handle(Event::Tick { now });

    // 真正进入睡眠行为 -> 返回 SleepZzz
    assert!(world.debug_trigger_behavior(Behavior::Sleep, now).is_ok());
    assert_eq!(world.behavior(), Behavior::Sleep);
    let zzz = ambient_overlay_from_world(&world, now).unwrap();
    assert_eq!(zzz.style.kind, AmbientKind::SleepZzz);
    assert!(zzz.style.intensity > 0.5);

    // 勿扰门控开启 -> 严格静默返回 None，关闭后恢复
    world.set_do_not_disturb(true);
    assert!(ambient_overlay_from_world(&world, now).is_none());
    world.set_do_not_disturb(false);
    assert_eq!(
        ambient_overlay_from_world(&world, now).unwrap().style.kind,
        AmbientKind::SleepZzz
    );

    // 密码框/捂眼隐私门控开启 -> 严格静默返回 None
    world.handle(Event::PasswordFocus { focused: true, now });
    assert!(ambient_overlay_from_world(&world, now).is_none());
}

#[test]
fn happy_hearts_appears_only_during_explicit_interaction_transient_window() {
    let mut world = test_world(101);
    let mut now = MonoMs(20_000);
    world.handle(Event::Tick { now });

    // 投喂小鱼干：0..2.5s 瞬态反馈窗口内显现 HappyHearts，且峰值高于起始淡入帧
    world.handle(Event::FeedTreat(TreatKind::Fish));
    let start_ov = ambient_overlay_from_world(&world, now).unwrap();
    assert_eq!(start_ov.style.kind, AmbientKind::HappyHearts);

    step_ticks(&mut world, &mut now, 1_000, 100);
    let peak_ov = ambient_overlay_from_world(&world, now).unwrap();
    assert_eq!(peak_ov.style.kind, AmbientKind::HappyHearts);
    assert!(peak_ov.style.intensity > start_ov.style.intensity);

    // 超过 2.5s 窗口后自动消失，即使仍在投喂尾段或 12s 余韵期内也不再常驻
    step_ticks(&mut world, &mut now, 1_600, 100);
    assert!(world.treat_active());
    assert!(ambient_overlay_from_world(&world, now).is_none());

    step_ticks(&mut world, &mut now, 2_500, 100);
    assert!(!world.treat_active());
    assert_eq!(
        world.ambient_mood_state(now).map(|s| s.kind),
        Some(AmbientMoodKind::HappyHearts)
    );
    assert!(ambient_overlay_from_world(&world, now).is_none());
}

#[test]
fn yarn_overlay_clamps_both_edges_into_safe_zone_at_2x_dpi() {
    let win = Point::new(400, 200);
    let left_out = YarnVisualState {
        x: -120.0,
        y: 10.0,
        vx: -180.0,
        spin_rad: f32::NAN,
        bounce_height: f32::INFINITY,
        bounce_squash: f32::NEG_INFINITY,
        active: true,
        bat_count: 1,
        bounce_count: 1,
    };
    let clamped_left = yarn_overlay_from_world(&left_out, win, 2.0).unwrap();
    assert_eq!(clamped_left.style.center, (YARN_SAFE_X.0, YARN_SAFE_Y.0));
    assert_eq!(clamped_left.style.roll_rad, 0.0);

    let right_out = YarnVisualState {
        x: 900.0,
        y: 900.0,
        vx: 180.0,
        spin_rad: 2.0,
        bounce_height: 3.0,
        bounce_squash: 0.2,
        active: true,
        bat_count: 2,
        bounce_count: 1,
    };
    let clamped_right = yarn_overlay_from_world(&right_out, win, 2.0).unwrap();
    assert_eq!(clamped_right.style.center, (YARN_SAFE_X.1, YARN_SAFE_Y.1));
}
