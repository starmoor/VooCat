//! ID-39 听声转耳/雷达耳（`EarSwivel`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn ear_swivel_parse_spec_quiet_affect_and_pose() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[22], MicroId::EarSwivel.index()),
        (24, MicroId::EarSwivel, 22)
    );
    assert_eq!(MicroId::EarSwivel.as_str(), "ear_swivel");
    for raw in ["ear_swivel", "ear-swivel", " EAR_SWIVEL "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::EarSwivel));
    }

    let s = MicroId::EarSwivel.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1000, 14_000));
    assert!((s.base_rate_per_sec - 0.045).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        (140, 520, 220)
    );
    assert_eq!(s.channels, ChannelMask::EARS.union(ChannelMask::HEAD));
    assert!(s.channels.intersects(MicroId::EarTwitch.spec().channels));
    assert!(s.channels.intersects(MicroId::HeadTilt.spec().channels));
    assert!(s.channels.intersects(MicroId::EarFlatten.spec().channels));
    assert!(
        !s.channels.intersects(
            ChannelMask::TAIL
                .union(ChannelMask::BODY)
                .union(ChannelMask::PAWS)
                .union(ChannelMask::EYES)
        )
    );
    assert!(!s.channels.intersects(MicroId::TailTipFlick.spec().channels));
    assert!(!s.channels.intersects(MicroId::DreamKick.spec().channels));

    assert!(
        [Behavior::Idle, Behavior::Watch, Behavior::Sleep]
            .iter()
            .all(|&h| s.hosts.contains(h))
    );
    assert!(
        [
            Behavior::Walk,
            Behavior::Held,
            Behavior::Groom,
            Behavior::Knead,
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::EarSwivel)
    };
    let calm = aff(0.0, 0.0, 0.0);
    assert_eq!(calm, 1.0);
    assert!(calm < aff(0.3, 0.0, 0.0) && aff(0.3, 0.0, 0.0) < aff(0.9, 0.0, 0.0));
    assert!(calm < aff(0.0, 0.3, 0.0) && aff(0.0, 0.3, 0.0) < aff(0.0, 0.9, 0.0));
    assert!(aff(0.0, 0.0, 0.8) < aff(0.0, 0.0, 0.3) && aff(0.0, 0.0, 0.3) < calm);
    assert!(aff(1.0, 1.0, 0.0) <= 2.0 && aff(0.0, 0.0, 1.0) >= 0.35);

    let (mut runner, mut cds) = (MicroRunner::new(239), CooldownBook::new());
    let (p, n, mut fires, mut now) = (Personality::default(), Needs::default(), 0u32, 0u64);
    while now < 300_000 {
        now += 100;
        let ctx = MicroContext {
            host: Behavior::Idle,
            host_elapsed_ms: now + 5_000,
            now: MonoMs(now),
            dt_ms: 100,
            policy: AmbientPolicy::Quiet,
            personality: &p,
            needs: &n,
            age_months: 12.0,
            activity: 0.0,
            recent_pet_60s: false,
            near_window_ledge: false,
            affect: Affect::default(),
        };
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::EarSwivel) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 EarSwivel 应允许在 Idle 正常触发");

    let (mut walk_runner, mut walk_cds) = (MicroRunner::new(239), CooldownBook::new());
    for step in 1..=200u64 {
        let ctx = MicroContext {
            host: Behavior::Walk,
            host_elapsed_ms: 10_000 + step * 100,
            now: MonoMs(step * 100),
            dt_ms: 100,
            policy: AmbientPolicy::Normal,
            personality: &p,
            needs: &n,
            age_months: 12.0,
            activity: 0.0,
            recent_pet_60s: false,
            near_window_ledge: false,
            affect: Affect::default(),
        };
        assert_ne!(
            walk_runner.tick(&ctx, &mut walk_cds).triggered_detail,
            Some(MicroId::EarSwivel)
        );
    }

    let total = s.envelope.total_ms();
    assert_eq!(total, 880);
    for variant in 0..3u8 {
        let base = Pose::default();
        let (mut min_tilt, mut max_tilt) = (f32::INFINITY, f32::NEG_INFINITY);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::EarSwivel,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(
                pose.ear_l.is_finite()
                    && pose.ear_r.is_finite()
                    && pose.head_tilt.is_finite()
                    && pose.head_dx.is_finite()
                    && pose.ear_l.abs() <= 20.0
                    && pose.ear_r.abs() <= 20.0
                    && pose.head_tilt.abs() <= 6.0
                    && pose.head_dx.abs() <= 3.0
            );
            assert_eq!(
                (
                    pose.head_dy,
                    pose.eye_open,
                    pose.tail_wag,
                    pose.tail_lift,
                    pose.body_dy,
                    pose.body_squash,
                    pose.paw_lift,
                    pose.leg_lift,
                ),
                (
                    base.head_dy,
                    base.eye_open,
                    base.tail_wag,
                    base.tail_lift,
                    base.body_dy,
                    base.body_squash,
                    base.paw_lift,
                    base.leg_lift,
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (pose.ear_l, pose.ear_r, pose.head_tilt, pose.head_dx),
                    (base.ear_l, base.ear_r, base.head_tilt, base.head_dx)
                );
            } else if (140..660).contains(&elapsed_ms) {
                match variant {
                    0 => assert!(pose.ear_l < -10.0 && pose.head_tilt < 0.0 && pose.head_dx < 0.0),
                    1 => assert!(pose.ear_r > 10.0 && pose.head_tilt > 0.0 && pose.head_dx > 0.0),
                    _ => {
                        assert!(pose.ear_l <= -9.5 && pose.ear_r >= 9.5);
                        min_tilt = min_tilt.min(pose.head_tilt);
                        max_tilt = max_tilt.max(pose.head_tilt);
                    }
                }
            }
        }
        if variant == 2 {
            assert!(
                max_tilt - min_tilt > 3.0,
                "变体 2 双耳交替雷达扫描应伴随头倾往复"
            );
        }
    }

    let mut nan_p = Pose {
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        head_tilt: f32::NEG_INFINITY,
        head_dx: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::EarSwivel,
            elapsed_ms: 360,
            variant: 2,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.ear_l.is_finite()
            && nan_p.ear_r.is_finite()
            && nan_p.head_tilt.is_finite()
            && nan_p.head_dx.is_finite()
    );

    let mut end_nan = Pose {
        ear_l: f32::NEG_INFINITY,
        ear_r: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::EarSwivel,
            elapsed_ms: total,
            variant: 0,
        },
        &mut end_nan,
    );
    assert!(end_nan.ear_l.is_infinite() && end_nan.ear_r.is_nan());
}
