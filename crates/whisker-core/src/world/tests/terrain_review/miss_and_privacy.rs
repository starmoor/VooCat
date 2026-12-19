//! 同拍快慢双通道丢失去重与密码框聚焦期间菜单静音捂眼回归测试。

use super::*;

#[test]
fn same_mono_fast_and_slow_miss_counts_once() {
    let mut w = world_on_floor(500);
    let mut t = 100u64;
    let rect = Rect::new(300, 600, 400, 300);
    land_cat_on_window(&mut w, 1, 10, rect, &mut t);

    t += 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    w.handle(Event::Windows(vec![]));
    assert!(w.support_lost());
    assert_eq!(w.behavior(), Behavior::Idle);

    // 同一 mono 的快慢双通道丢失只计 1 次；跨过 240ms 仅靠 Tick 不应掉落。
    t += COYOTE_LOST_MS + 100;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(w.behavior(), Behavior::Idle);

    // 第二个不同 mono 的丢失观测到达后立刻切入 Drop。
    w.handle(Event::WindowTracked {
        id: 1,
        state: None,
        now: MonoMs(t),
    });
    assert_eq!(w.behavior(), Behavior::Drop);
}

#[test]
fn menu_action_during_password_focus_wakes_silently_and_covers_immediately() {
    let mut w = world_on_floor(500);
    let t = 100u64;
    force_world_behavior(&mut w, Behavior::Sleep, MonoMs(t));
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(t + 50),
    });
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.cover_phase(), CoverPhase::Off);

    // B-P2-3: 隐私门控早于 wake_behavior，密码框聚焦期间菜单照料不得唤醒睡猫或说话。
    let fx = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(t + 100),
    });
    assert_eq!(
        w.behavior(),
        Behavior::Sleep,
        "隐私门控期间菜单不得唤醒睡猫"
    );
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::Speak { .. })),
        "密码框聚焦期间菜单动作不得发出 Speak: {fx:?}"
    );
    assert_eq!(w.cover_phase(), CoverPhase::Off);

    // 已清醒状态下在密码框聚焦期间点选菜单，同样静音并保持捂眼。
    w.wake_behavior(MonoMs(t + 120));
    let fx_awake = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(t + 140),
    });
    assert!(!fx_awake.iter().any(|e| matches!(e, Effect::Speak { .. })));
    assert_eq!(w.cover_phase(), CoverPhase::Covering);
}
