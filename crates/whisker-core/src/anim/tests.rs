//! 动画状态单元测试：眨眼开合、呼吸周期、转身迟滞、视线夹取与 DPI 互动范围。

use super::*;

#[test]
fn blink_opens_closes_opens() {
    let mut a = Anim::new(7);
    let start = a.next_blink;
    a.advance(MonoMs(start.0 - 1));
    assert!(!a.is_blinking());
    a.advance(start);
    assert!(a.is_blinking());
    assert_eq!(a.pose(start).eye_open, 1.0);
    assert!(a.pose(MonoMs(start.0 + 70)).eye_open < 0.05);
    a.advance(MonoMs(start.0 + BLINK_MS));
    assert!(!a.is_blinking());
    assert!(a.next_blink.0 >= start.0 + BLINK_MS + BLINK_GAP_MIN_MS);
}

#[test]
fn breathing_is_small_and_periodic() {
    let a = Anim::new(1);
    let t0 = a.pose(MonoMs(0)).body_dy;
    let t80 = a.pose(MonoMs(800)).body_dy;
    assert!(t80 > t0 && t80 <= 1.21);
    assert!((a.pose(MonoMs(3200)).body_dy - t0).abs() < 0.01);
}

#[test]
fn facing_has_hysteresis() {
    let mut a = Anim::new(3);
    let anchor = Point::new(500, 500);
    a.watch(Point::new(400, 500), anchor);
    assert!(a.pose(MonoMs(0)).flip);
    a.watch(Point::new(520, 500), anchor);
    assert!(a.pose(MonoMs(0)).flip, "还在迟滞带里，不该转身");
    a.watch(Point::new(560, 500), anchor);
    assert!(!a.pose(MonoMs(0)).flip);
}

#[test]
fn gaze_is_clamped() {
    let mut a = Anim::new(3);
    a.watch(Point::new(5000, -5000), Point::new(0, 0));
    let p = a.pose(MonoMs(0));
    assert_eq!((p.gaze_x, p.gaze_y), (1.0, -1.0));
}

#[test]
fn gated_facing_ignores_far_and_brief_cursor_then_turns_after_dwell() {
    let mut a = Anim::new(5);
    let anchor = Point::new(500, 500);
    // 远处光标即使停很久也不转身。
    for _ in 0..30 {
        a.update_facing(Point::new(100, 500), anchor, 1.0, 100);
    }
    assert!(!a.facing_left(), "超出互动范围不该转身");

    // 近处短暂划过不转身，离开后快速衰减不会累积触发。
    for _ in 0..6 {
        a.update_facing(Point::new(400, 500), anchor, 1.0, 100);
    }
    assert!(!a.facing_left());
    for _ in 0..3 {
        a.update_facing(Point::new(100, 500), anchor, 1.0, 100);
    }
    for _ in 0..8 {
        a.update_facing(Point::new(400, 500), anchor, 1.0, 100);
    }
    assert!(!a.facing_left(), "离开后停留应已衰减，不该把两次路过拼满");

    // 补齐剩余 400ms 达到 1200ms 后转身朝左。
    for _ in 0..4 {
        a.update_facing(Point::new(400, 500), anchor, 1.0, 100);
    }
    assert!(a.facing_left(), "近处停留满阈值应转身");

    // 冷却期内立刻切到右侧并停留 1200ms 不会翻回。
    for _ in 0..12 {
        a.update_facing(Point::new(600, 500), anchor, 1.0, 100);
    }
    assert!(a.facing_left(), "转身冷却期内不应立刻翻回");

    // 走完剩余 300ms 冷却后再停 1200ms 才翻回朝右。
    for _ in 0..15 {
        a.update_facing(Point::new(600, 500), anchor, 1.0, 100);
    }
    assert!(!a.facing_left(), "冷却结束并重新停满阈值后应转回");
}

#[test]
fn gated_facing_respects_dpi_scale_and_deadzone() {
    let mut a = Anim::new(9);
    let anchor = Point::new(500, 500);
    // scale=2.0 时迟滞带为 72 物理像素，偏移 60 不触发转身。
    for _ in 0..20 {
        a.update_facing(Point::new(440, 500), anchor, 2.0, 100);
    }
    assert!(!a.facing_left(), "高 DPI 下仍在中心死区内");
    // scale=2.0 时互动半径为 440 物理像素，偏移 350 停满阈值应触发转身。
    for _ in 0..12 {
        a.update_facing(Point::new(150, 500), anchor, 2.0, 100);
    }
    assert!(a.facing_left(), "高 DPI 下互动范围应随缩放放大");
}
