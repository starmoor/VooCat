//! 运行时连续眉眼通道（`Affect` 与行为状态机联动）的单元测试。

use super::*;
use crate::{
    affect::AffectChannel,
    behavior::MicroId,
    pose::{Emotion, Pose},
    stats::{Delta, Stat},
};

mod ear_droop;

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
