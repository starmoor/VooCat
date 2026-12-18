//! 待机姿演变单元测试：验证 `Stand → Sit → Lie` 阈值、安静模式切换与计时重置。

use super::cases::ctx;
use super::*;
use crate::{
    apps::Category,
    perceive::{Perception, WindowInfo},
};

fn idle_only_ctx<'a>(perception: &'a Perception) -> Context<'a> {
    let mut c = ctx(perception, Rect::new(500, 752, 192, 288));
    c.action_weights = ActionWeights {
        walk: 0.0,
        jump: 0.0,
        groom: 0.0,
        yawn: 0.0,
        idle: 1.0,
    };
    c
}

fn fullscreen_perception() -> Perception {
    let mut p = Perception::new();
    p.snapshot_windows(vec![WindowInfo {
        id: 1,
        pid: 1,
        rect: Rect::new(0, 0, 1920, 1080),
        title: "Movie".into(),
        app: "mpv.exe".into(),
        category: Category::Media,
        minimized: false,
        fullscreen: true,
    }]);
    p
}

fn calm_idle_cat() -> BehaviorState {
    let mut b = BehaviorState::new(Point::new(500, 752), 77);
    b.set_wander(WanderFrequency::Off);
    b.awake_budget_ms = 60 * 60_000;
    b
}

fn assert_mode(b: &BehaviorState, now: MonoMs, expected: BodyMode, label: &str) {
    assert_eq!(b.current, Behavior::Idle, "{label}: 应保持 Idle");
    assert_eq!(b.body_mode(now), expected, "{label}: body_mode 不符");
    assert_eq!(
        b.pose(now, &Pose::default()).mode,
        expected,
        "{label}: pose.mode 应与 body_mode 严格一致"
    );
}

#[test]
fn normal_idle_thresholds_and_head_center_transition() {
    let p = Perception::new();
    let c = idle_only_ctx(&p);
    let mut b = calm_idle_cat();
    let mut prev = 0u64;

    for (ms, expected) in [
        (0, BodyMode::Stand),
        (5_000, BodyMode::Stand),
        (5_001, BodyMode::Sit),
        (46_000, BodyMode::Sit),
        (120_000, BodyMode::Sit),
        (120_001, BodyMode::Lie),
        (180_000, BodyMode::Lie),
    ] {
        let now = MonoMs(ms);
        b.tick(now, ms.saturating_sub(prev), &c);
        prev = ms;
        assert_mode(&b, now, expected, &format!("normal t={ms}ms"));
    }

    let sit_head = b.head_center(MonoMs(120_000), &c);
    let lie_head = b.head_center(MonoMs(120_001), &c);
    assert_ne!(sit_head, lie_head, "Sit → Lie 时 head_center 应随之切换");
}

#[test]
fn quiet_mode_lowers_lie_threshold_and_falls_back_on_exit() {
    let p_normal = Perception::new();
    let p_quiet = fullscreen_perception();
    let c_normal = idle_only_ctx(&p_normal);
    let c_quiet = idle_only_ctx(&p_quiet);
    let mut b = calm_idle_cat();

    b.tick(MonoMs(0), 0, &c_quiet);
    assert_mode(&b, MonoMs(0), BodyMode::Stand, "quiet t=0");

    b.tick(MonoMs(45_000), 100, &c_quiet);
    assert_mode(&b, MonoMs(45_000), BodyMode::Sit, "quiet t=45s");
    let sit_head = b.head_center(MonoMs(45_000), &c_quiet);

    b.tick(MonoMs(45_001), 1, &c_quiet);
    assert_mode(&b, MonoMs(45_001), BodyMode::Lie, "quiet t=45.001s");
    let lie_head = b.head_center(MonoMs(45_001), &c_quiet);
    assert_ne!(
        sit_head, lie_head,
        "安静模式 Sit → Lie 时 head_center 应切换"
    );

    // 退出 Quiet 且 45s < t <= 120s 时自然回落为 Sit。
    b.tick(MonoMs(60_000), 100, &c_normal);
    assert_mode(&b, MonoMs(60_000), BodyMode::Sit, "exit quiet t=60s");
    assert_eq!(b.head_center(MonoMs(60_000), &c_normal), sit_head);

    // 再次进入 Quiet 立即切回 Lie；跨过 120s 后退出 Quiet 仍保持 Lie。
    b.tick(MonoMs(120_001), 100, &c_quiet);
    assert_mode(&b, MonoMs(120_001), BodyMode::Lie, "quiet t=120.001s");

    b.tick(MonoMs(125_000), 100, &c_normal);
    assert_mode(&b, MonoMs(125_000), BodyMode::Lie, "exit quiet t=125s");
}

#[test]
fn leaving_and_reentering_idle_resets_posture_to_stand() {
    let p = Perception::new();
    let c = idle_only_ctx(&p);
    let mut b = calm_idle_cat();

    b.tick(MonoMs(0), 0, &c);
    b.tick(MonoMs(125_000), 100, &c);
    assert_mode(&b, MonoMs(125_000), BodyMode::Lie, "before leave");

    // 切离 Idle 进入 Watch，再等待 Watch 到期回到 Idle。
    b.perform(Behavior::Watch, MonoMs(125_000), &c);
    assert_eq!(b.current, Behavior::Watch);
    assert_eq!(b.body_mode(MonoMs(125_000)), BodyMode::Sit);

    let reenter = MonoMs(125_000 + WATCH_MAX_MS + 100);
    b.tick(reenter, 100, &c);
    assert_mode(&b, reenter, BodyMode::Stand, "reenter idle");

    let at_5s = MonoMs(reenter.0 + 5_000);
    b.tick(at_5s, 100, &c);
    assert_mode(&b, at_5s, BodyMode::Stand, "reenter + 5s");

    let after_5s = MonoMs(reenter.0 + 5_001);
    b.tick(after_5s, 1, &c);
    assert_mode(&b, after_5s, BodyMode::Sit, "reenter + 5.001s");
}
