//! 饥饿/口渴垂耳单调递增、极值夹取与非有限值/抑制态保护单元测试。

use super::*;

fn set_ht(w: &mut World, hunger: f32, thirst: f32) {
    let c = w.stats.needs();
    let d = |stat, amount| Delta { stat, amount };
    w.stats.apply_deltas(&[
        d(Stat::Hunger, hunger - c.hunger),
        d(Stat::Thirst, thirst - c.thirst),
    ]);
}

fn ear_tuple(p: Pose) -> (f32, f32, f32) {
    (p.ear_l, p.ear_r, p.head_dy)
}

#[test]
fn hungry_and_thirsty_ear_droop_ramps_monotonically_and_clamps() {
    let mut w = fresh_world();
    w.handle(Event::Tick { now: MonoMs(0) });
    let base = w.pose(MonoMs(0));
    set_ht(&mut w, 70.0, 75.0);
    let edge = w.pose(MonoMs(0));
    assert_eq!(
        (ear_tuple(edge), edge.brow_tilt),
        (ear_tuple(base), base.brow_tilt)
    );

    set_ht(&mut w, 85.0, 25.0);
    let h85 = w.pose(MonoMs(0));
    set_ht(&mut w, 100.0, 25.0);
    let h100 = w.pose(MonoMs(0));
    assert!((h85.ear_l + 6.0).abs() < 1e-3 && (h85.ear_r - 6.0).abs() < 1e-3);
    assert!((h100.ear_l + 12.0).abs() < 1e-3 && (h100.ear_r - 12.0).abs() < 1e-3);
    assert!(h100.ear_l < h85.ear_l && h85.ear_r < h100.ear_r);
    assert!((h100.brow_tilt + 0.14).abs() < 1e-3 && h100.brow_tilt < h85.brow_tilt);
    assert!((h100.head_dy - base.head_dy - 1.2).abs() < 1e-3);

    set_ht(&mut w, 30.0, 87.5);
    let t87 = w.pose(MonoMs(0));
    set_ht(&mut w, 30.0, 100.0);
    let t100 = w.pose(MonoMs(0));
    assert!((t87.ear_r - 6.0).abs() < 1e-3 && (t100.ear_r - 12.0).abs() < 1e-3);
    set_ht(&mut w, 85.0, 100.0);
    let both = w.pose(MonoMs(0));
    assert!((both.ear_r - 12.0).abs() < 1e-3 && (both.ear_l + 12.0).abs() < 1e-3);

    // 非 Idle/Watch 仍轻垂耳但不叠加 head_dy，极端耳角夹取 [-90, 90]。
    w.behavior.current = Behavior::Walk;
    let mut walk_p = Pose::default();
    w.apply_expression(&mut walk_p);
    assert!((walk_p.ear_r - 12.0).abs() < 1e-3 && walk_p.head_dy == 0.0);
    let mut ext = Pose::default();
    (ext.ear_l, ext.ear_r) = (-85.0, 85.0);
    w.apply_expression(&mut ext);
    assert_eq!((ext.ear_l, ext.ear_r), (-90.0, 90.0));
}

#[test]
fn need_droop_guards_non_finite_and_suppressed_states() {
    for (h, t, exp) in [
        (f32::NAN, f32::NAN, 0.0),
        (f32::INFINITY, f32::NEG_INFINITY, 0.0),
        (f32::NAN, 100.0, 1.0),
        (85.0, f32::INFINITY, 0.5),
    ] {
        let d = crate::world::expression::need_droop(h, t);
        assert!(d.is_finite() && (d - exp).abs() < 1e-5, "{h}/{t}->{d}");
    }
    let mut w = fresh_world();
    w.handle(Event::Tick { now: MonoMs(0) });
    set_ht(&mut w, 100.0, 100.0);

    let mut np = Pose::default();
    (np.ear_l, np.ear_r, np.head_dy) = (f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
    w.apply_expression(&mut np);
    assert!((np.ear_l + 12.0).abs() < 1e-3 && (np.ear_r - 12.0).abs() < 1e-3);
    assert!((np.head_dy - 1.2).abs() < 1e-3);

    let mut panic_p = Pose {
        emotion: Emotion::Panic,
        ..Pose::default()
    };
    w.apply_expression(&mut panic_p);
    assert_eq!(ear_tuple(panic_p), (0.0, 0.0, 0.0));

    for beh in [
        Behavior::Sleep,
        Behavior::Held,
        Behavior::Drop,
        Behavior::Jump,
        Behavior::ChaseCursor,
        Behavior::Pounce,
        Behavior::Knead,
    ] {
        w.behavior.current = beh;
        let mut p = Pose::default();
        w.apply_expression(&mut p);
        assert_eq!(ear_tuple(p), (0.0, 0.0, 0.0), "{beh:?}");
    }

    w.behavior.current = Behavior::Idle;
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(100),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Covering);
    let cov = w.pose(MonoMs(100));
    assert_eq!((cov.ear_l, cov.ear_r, cov.brow_tilt), (0.0, 0.0, 0.0));
}
