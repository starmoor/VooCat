//! 运行时连续眉眼通道（`Affect` 与行为状态机联动）的单元测试。

use super::*;
use crate::{
    affect::AffectChannel,
    behavior::MicroId,
    pose::{Emotion, Pose},
    stats::{Delta, Stat},
};

fn fresh_world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    World::new(Point::new(500, 752), Point::new(192, 288), work, 42)
}

#[test]
fn calm_idle_keeps_all_expression_channels_at_exact_zero() {
    let mut w = fresh_world();
    w.handle(Event::Tick { now: MonoMs(0) });
    assert_eq!(w.behavior(), Behavior::Idle);
    assert_eq!(w.affect(), crate::affect::Affect::default());
    let p = w.pose(MonoMs(0));
    assert_eq!((p.brow_press, p.brow_tilt, p.lower_lid), (0.0, 0.0, 0.0));
}

#[test]
fn affect_impulses_drive_signed_expression_channels_and_decay_back_to_zero() {
    let mut w = fresh_world();
    w.handle(Event::Tick { now: MonoMs(0) });

    // 1. Anger -> 倒八压眉（brow_press > 0, brow_tilt > 0）
    w.apply_affect_impulse(AffectChannel::Anger, 0.85);
    let angry = w.pose(MonoMs(16));
    assert!(
        angry.brow_press >= 0.35 && angry.brow_press <= 0.65,
        "anger brow_press={}",
        angry.brow_press
    );
    assert!(
        angry.brow_tilt >= 0.45 && angry.brow_tilt <= 0.80,
        "anger brow_tilt={}",
        angry.brow_tilt
    );

    // 2. 长时间无事件推进 Observe 后 Affect 指数衰减归零，眉眼随之回零（15:00 CST，避开早安窗）。
    w.handle(Event::Observe {
        now: UnixMs(7 * 3_600_000),
        mono: MonoMs(16),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    w.affect.tick(3_600_000);
    let calmed = w.pose(MonoMs(32));
    assert_eq!(
        (calmed.brow_press, calmed.brow_tilt, calmed.lower_lid),
        (0.0, 0.0, 0.0)
    );

    // 3. Fear -> 八字委屈眉（brow_tilt < 0, brow_press 轻度正向联动）
    w.apply_affect_impulse(AffectChannel::Fear, 0.85);
    let scared = w.pose(MonoMs(48));
    assert!(
        scared.brow_tilt <= -0.25 && scared.brow_tilt >= -0.55,
        "fear brow_tilt={}",
        scared.brow_tilt
    );
    assert!(
        scared.brow_press > 0.05 && scared.brow_press <= 0.35,
        "fear brow_press={}",
        scared.brow_press
    );

    // 4. Joy -> 柔和上推下眼睑眯笑（lower_lid > 0）
    w.affect.tick(3_600_000);
    w.apply_affect_impulse(AffectChannel::Joy, 0.85);
    let happy = w.pose(MonoMs(64));
    assert!(
        happy.lower_lid >= 0.30 && happy.lower_lid <= 0.60,
        "joy lower_lid={}",
        happy.lower_lid
    );
}

#[test]
fn behaviors_and_micros_drive_bounded_expressions() {
    // 1. Knead 踩奶 -> 温和眯笑 lower_lid
    let mut w = fresh_world();
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::Perform {
        behavior: Behavior::Knead,
        now: MonoMs(16),
    });
    w.handle(Event::Tick { now: MonoMs(32) });
    let knead = w.pose(MonoMs(32));
    assert!(
        knead.lower_lid >= 0.30 && knead.lower_lid <= 0.65,
        "knead lower_lid={}",
        knead.lower_lid
    );

    // 2. Held 顺从（委屈八字）vs Held + ScruffStruggle（挣扎倒八）
    let mut w_held = fresh_world();
    w_held.handle(Event::Tick { now: MonoMs(0) });
    w_held.handle(Event::DragStart {
        pos: Point::new(596, 860),
    });
    w_held.handle(Event::Tick { now: MonoMs(16) });
    let docile = w_held.pose(MonoMs(16));
    assert_eq!(w_held.behavior(), Behavior::Held);
    assert!(
        docile.brow_tilt <= -0.20,
        "docile held should pout: brow_tilt={}",
        docile.brow_tilt
    );

    w_held
        .force_micro(MicroId::ScruffStruggle, Some(0))
        .expect("Held should allow ScruffStruggle");
    for step in 1..=8 {
        w_held.handle(Event::Tick {
            now: MonoMs(16 + step * 16),
        });
    }
    let struggle = w_held.pose(MonoMs(144));
    assert!(
        struggle.brow_press >= 0.35 && struggle.brow_tilt >= 0.45,
        "struggle held should glare: press={}, tilt={}",
        struggle.brow_press,
        struggle.brow_tilt
    );

    // 3. ChaseCursor 专注压眼
    let mut w_chase = fresh_world();
    w_chase.handle(Event::Tick { now: MonoMs(0) });
    w_chase.behavior.current = Behavior::ChaseCursor;
    let chase = w_chase.pose(MonoMs(16));
    assert!(
        chase.brow_press >= 0.25 && chase.brow_tilt >= 0.20,
        "chase should focus: press={}, tilt={}",
        chase.brow_press,
        chase.brow_tilt
    );

    // 4. HeadTilt 微动作 -> 好奇挑眉（brow_press < 0）
    let mut w_curious = fresh_world();
    w_curious.handle(Event::Tick { now: MonoMs(0) });
    w_curious
        .force_micro(MicroId::HeadTilt, Some(0))
        .expect("Idle should allow HeadTilt");
    for step in 1..=10 {
        w_curious.handle(Event::Tick {
            now: MonoMs(step * 16),
        });
    }
    let curious = w_curious.pose(MonoMs(160));
    assert!(
        curious.brow_press <= -0.20,
        "HeadTilt should raise brow: press={}",
        curious.brow_press
    );

    // 5. 高疲劳 -> 犯困上下睑轻度收拢
    let mut w_tired = fresh_world();
    w_tired.handle(Event::Tick { now: MonoMs(0) });
    w_tired.stats.apply_deltas(&[Delta {
        stat: Stat::Fatigue,
        amount: 75.0,
    }]);
    let tired = w_tired.pose(MonoMs(16));
    assert!(
        tired.brow_press >= 0.15 && tired.lower_lid >= 0.15,
        "high fatigue should look sleepy: press={}, lower={}",
        tired.brow_press,
        tired.lower_lid
    );

    // 所有采样值均有限且在合法区间内。
    for p in [knead, docile, struggle, chase, curious, tired] {
        assert!(p.brow_press.is_finite() && (-1.0..=1.0).contains(&p.brow_press));
        assert!(p.brow_tilt.is_finite() && (-1.0..=1.0).contains(&p.brow_tilt));
        assert!(p.lower_lid.is_finite() && (0.0..=1.0).contains(&p.lower_lid));
    }
}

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
