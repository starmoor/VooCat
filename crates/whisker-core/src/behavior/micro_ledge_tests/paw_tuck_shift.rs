//! ID-39 换爪重垫/卧姿微调（`PawTuckShift`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn paw_tuck_shift_parse_spec_quiet_affect_and_pose() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[23], MicroId::PawTuckShift.index()),
        (26, MicroId::PawTuckShift, 23)
    );
    assert_eq!(MicroId::PawTuckShift.as_str(), "paw_tuck_shift");
    for raw in ["paw_tuck_shift", "paw-tuck-shift", " PAW_TUCK_SHIFT "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::PawTuckShift));
    }

    let s = MicroId::PawTuckShift.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1500, 18_000));
    assert!((s.base_rate_per_sec - 0.04).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        (180, 560, 240)
    );
    assert_eq!(s.channels, ChannelMask::PAWS.union(ChannelMask::BODY));
    assert!(s.channels.intersects(MicroId::PawShake.spec().channels));
    assert!(s.channels.intersects(MicroId::LoafTuck.spec().channels));
    assert!(s.channels.intersects(MicroId::DreamKick.spec().channels));
    assert!(
        !s.channels.intersects(
            ChannelMask::HEAD
                .union(ChannelMask::EARS)
                .union(ChannelMask::EYES)
                .union(ChannelMask::TAIL)
        )
    );
    assert!(!s.channels.intersects(MicroId::EarSwivel.spec().channels));
    assert!(!s.channels.intersects(MicroId::TailTipFlick.spec().channels));

    assert!(
        [Behavior::Idle, Behavior::Sleep]
            .iter()
            .all(|&h| s.hosts.contains(h))
    );
    assert!(
        [
            Behavior::Watch,
            Behavior::Walk,
            Behavior::Held,
            Behavior::Groom,
            Behavior::Knead,
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::PawTuckShift)
    };
    let calm = aff(0.0, 0.0, 0.0);
    assert_eq!(calm, 1.0);
    assert!(calm < aff(0.3, 0.0, 0.0) && aff(0.3, 0.0, 0.0) < aff(0.9, 0.0, 0.0));
    assert!(aff(0.0, 0.8, 0.0) < aff(0.0, 0.3, 0.0) && aff(0.0, 0.3, 0.0) < calm);
    assert!(aff(0.0, 0.0, 0.8) < aff(0.0, 0.0, 0.3) && aff(0.0, 0.0, 0.3) < calm);
    assert!(aff(1.0, 0.0, 0.0) <= 2.0 && aff(0.0, 1.0, 1.0) >= 0.35);

    let (mut runner, mut cds) = (MicroRunner::new(257), CooldownBook::new());
    let (p, n, mut fires, mut now) = (Personality::default(), Needs::default(), 0u32, 0u64);
    while now < 600_000 {
        now += 100;
        let ctx = MicroContext {
            host: Behavior::Sleep,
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::PawTuckShift) {
            fires += 1;
        }
    }
    assert!(
        fires >= 1,
        "安静模式下 PawTuckShift 应允许在 Sleep 正常触发"
    );

    let (mut walk_runner, mut walk_cds) = (MicroRunner::new(257), CooldownBook::new());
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
            Some(MicroId::PawTuckShift)
        );
    }

    let total = s.envelope.total_ms();
    assert_eq!(total, 980);
    for variant in 0..3u8 {
        let base = Pose {
            paw_spread: 0.3,
            ..Pose::default()
        };
        let (mut min_tilt, mut max_tilt) = (f32::INFINITY, f32::NEG_INFINITY);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::PawTuckShift,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(
                pose.leg_dx[0].is_finite()
                    && pose.leg_dx[1].is_finite()
                    && pose.leg_lift[0].is_finite()
                    && pose.leg_lift[1].is_finite()
                    && pose.paw_lift[0].is_finite()
                    && pose.paw_lift[1].is_finite()
                    && (0.0..=1.0).contains(&pose.paw_spread)
                    && pose.body_dy.is_finite()
                    && pose.body_squash.is_finite()
                    && pose.body_squash >= 0.65
                    && pose.body_tilt.is_finite()
                    && pose.paw_lift[0] <= 6.0
                    && pose.paw_lift[1] <= 6.0
                    && pose.body_tilt.abs() <= 3.0
            );
            assert_eq!(
                (
                    pose.head_dx,
                    pose.head_dy,
                    pose.head_tilt,
                    pose.ear_l,
                    pose.ear_r,
                    pose.eye_open,
                    pose.tail_wag,
                    pose.tail_lift,
                    &pose.leg_dx[2..],
                    &pose.leg_lift[2..],
                ),
                (
                    base.head_dx,
                    base.head_dy,
                    base.head_tilt,
                    base.ear_l,
                    base.ear_r,
                    base.eye_open,
                    base.tail_wag,
                    base.tail_lift,
                    &base.leg_dx[2..],
                    &base.leg_lift[2..],
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (
                        pose.leg_dx,
                        pose.leg_lift,
                        pose.paw_lift,
                        pose.paw_spread,
                        pose.body_dy,
                        pose.body_squash,
                        pose.body_tilt,
                    ),
                    (
                        base.leg_dx,
                        base.leg_lift,
                        base.paw_lift,
                        base.paw_spread,
                        base.body_dy,
                        base.body_squash,
                        base.body_tilt,
                    )
                );
            } else if (180..740).contains(&elapsed_ms) {
                assert!(pose.body_dy > base.body_dy && pose.body_squash < base.body_squash);
                assert!(pose.paw_spread < base.paw_spread);
                match variant {
                    0 => assert!(pose.paw_lift[0] > pose.paw_lift[1] && pose.leg_dx[0] < -2.0),
                    1 => assert!(pose.paw_lift[1] > pose.paw_lift[0] && pose.leg_dx[1] < -2.0),
                    _ => {
                        min_tilt = min_tilt.min(pose.body_tilt);
                        max_tilt = max_tilt.max(pose.body_tilt);
                    }
                }
            }
        }
        if variant == 2 {
            assert!(
                max_tilt - min_tilt > 1.8,
                "变体 2 双前爪交替重垫应伴随轻微重心左右起伏"
            );
        }
    }

    let mut nan_p = Pose {
        leg_dx: [f32::NAN, f32::INFINITY, 0.0, 0.0],
        leg_lift: [f32::NEG_INFINITY, f32::NAN, 0.0, 0.0],
        paw_lift: [f32::NAN, f32::INFINITY],
        paw_spread: f32::NAN,
        body_dy: f32::INFINITY,
        body_squash: f32::NAN,
        body_tilt: f32::NEG_INFINITY,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::PawTuckShift,
            elapsed_ms: 420,
            variant: 2,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.leg_dx[0].is_finite()
            && nan_p.leg_dx[1].is_finite()
            && nan_p.leg_lift[0].is_finite()
            && nan_p.leg_lift[1].is_finite()
            && nan_p.paw_lift[0].is_finite()
            && nan_p.paw_lift[1].is_finite()
            && (0.0..=1.0).contains(&nan_p.paw_spread)
            && nan_p.body_dy.is_finite()
            && nan_p.body_squash.is_finite()
            && nan_p.body_squash >= 0.65
            && nan_p.body_tilt.is_finite()
    );

    let mut end_nan = Pose {
        body_dy: f32::NEG_INFINITY,
        body_tilt: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::PawTuckShift,
            elapsed_ms: total,
            variant: 0,
        },
        &mut end_nan,
    );
    assert!(end_nan.body_dy.is_infinite() && end_nan.body_tilt.is_nan());
}
