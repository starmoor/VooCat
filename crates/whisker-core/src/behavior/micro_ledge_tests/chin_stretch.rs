//! ID-39 抬头舒颈/伸下巴（`ChinStretch`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn chin_stretch_parse_spec_quiet_affect_and_pose() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[24], MicroId::ChinStretch.index()),
        (26, MicroId::ChinStretch, 24)
    );
    assert_eq!(MicroId::ChinStretch.as_str(), "chin_stretch");
    for raw in ["chin_stretch", "chin-stretch", " CHIN_STRETCH "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::ChinStretch));
    }

    let s = MicroId::ChinStretch.spec();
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
        (240, 680, 280)
    );
    assert_eq!(s.channels, ChannelMask::HEAD.union(ChannelMask::BODY));
    assert!(s.channels.intersects(MicroId::Sneeze.spec().channels));
    assert!(s.channels.intersects(MicroId::PawTuckShift.spec().channels));
    assert!(
        !s.channels.intersects(
            ChannelMask::EARS
                .union(ChannelMask::EYES)
                .union(ChannelMask::TAIL)
                .union(ChannelMask::PAWS)
        )
    );
    assert!(!s.channels.intersects(MicroId::EarTwitch.spec().channels));
    assert!(!s.channels.intersects(MicroId::TailTipFlick.spec().channels));

    assert!(
        [Behavior::Idle, Behavior::Watch]
            .iter()
            .all(|&h| s.hosts.contains(h))
    );
    assert!(
        [
            Behavior::Sleep,
            Behavior::Walk,
            Behavior::Held,
            Behavior::Groom,
            Behavior::Knead,
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::ChinStretch)
    };
    let calm = aff(0.0, 0.0, 0.0);
    assert_eq!(calm, 1.0);
    assert!(calm < aff(0.3, 0.0, 0.0) && aff(0.3, 0.0, 0.0) < aff(0.9, 0.0, 0.0));
    assert!(aff(0.0, 0.8, 0.0) < aff(0.0, 0.3, 0.0) && aff(0.0, 0.3, 0.0) < calm);
    assert!(aff(0.0, 0.0, 0.8) < aff(0.0, 0.0, 0.3) && aff(0.0, 0.0, 0.3) < calm);
    assert!(aff(1.0, 0.0, 0.0) <= 2.0 && aff(0.0, 1.0, 1.0) >= 0.35);

    let (mut runner, mut cds) = (MicroRunner::new(263), CooldownBook::new());
    let (p, n, mut fires, mut now) = (Personality::default(), Needs::default(), 0u32, 0u64);
    while now < 600_000 {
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::ChinStretch) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 ChinStretch 应允许在 Idle 正常触发");

    let (mut sleep_runner, mut sleep_cds) = (MicroRunner::new(263), CooldownBook::new());
    for step in 1..=200u64 {
        let ctx = MicroContext {
            host: Behavior::Sleep,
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
            sleep_runner.tick(&ctx, &mut sleep_cds).triggered_detail,
            Some(MicroId::ChinStretch)
        );
    }

    let total = s.envelope.total_ms();
    assert_eq!(total, 1200);
    for variant in 0..3u8 {
        let base = Pose::default();
        let (mut min_tilt, mut max_tilt) = (f32::INFINITY, f32::NEG_INFINITY);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::ChinStretch,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(
                pose.head_dx.is_finite()
                    && pose.head_dy.is_finite()
                    && pose.head_tilt.is_finite()
                    && (0.0..=1.0).contains(&pose.neck_stretch)
                    && pose.body_dy.is_finite()
                    && (0.65..=1.30).contains(&pose.body_squash)
                    && pose.body_tilt.is_finite()
                    && (-1.0..=1.0).contains(&pose.spine_arch)
                    && pose.head_tilt.abs() <= 10.0
                    && pose.body_tilt.abs() <= 4.0
            );
            assert_eq!(
                (
                    pose.ear_l,
                    pose.ear_r,
                    pose.eye_open,
                    pose.pupil_scale,
                    pose.tail_wag,
                    pose.tail_lift,
                    pose.leg_dx,
                    pose.leg_lift,
                    pose.paw_lift,
                    pose.paw_spread,
                ),
                (
                    base.ear_l,
                    base.ear_r,
                    base.eye_open,
                    base.pupil_scale,
                    base.tail_wag,
                    base.tail_lift,
                    base.leg_dx,
                    base.leg_lift,
                    base.paw_lift,
                    base.paw_spread,
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (
                        pose.head_dx,
                        pose.head_dy,
                        pose.head_tilt,
                        pose.neck_stretch,
                        pose.body_dy,
                        pose.body_squash,
                        pose.body_tilt,
                        pose.spine_arch,
                    ),
                    (
                        base.head_dx,
                        base.head_dy,
                        base.head_tilt,
                        base.neck_stretch,
                        base.body_dy,
                        base.body_squash,
                        base.body_tilt,
                        base.spine_arch,
                    )
                );
            } else if (240..920).contains(&elapsed_ms) {
                assert!(
                    pose.head_dy < base.head_dy
                        && pose.head_dx > base.head_dx
                        && pose.neck_stretch > base.neck_stretch
                        && pose.body_dy < base.body_dy
                        && pose.body_squash > base.body_squash
                );
                match variant {
                    0 => assert!(pose.head_tilt < -4.0),
                    1 => assert!(pose.head_tilt > 4.0),
                    _ => {
                        min_tilt = min_tilt.min(pose.head_tilt);
                        max_tilt = max_tilt.max(pose.head_tilt);
                    }
                }
            }
        }
        if variant == 2 {
            assert!(
                max_tilt - min_tilt > 1.8,
                "变体 2 抬头舒颈应伴随轻幅舒缓摇摆"
            );
        }
    }

    let mut nan_p = Pose {
        head_dx: f32::NAN,
        head_dy: f32::INFINITY,
        head_tilt: f32::NEG_INFINITY,
        neck_stretch: f32::NAN,
        body_dy: f32::INFINITY,
        body_squash: f32::NAN,
        body_tilt: f32::NEG_INFINITY,
        spine_arch: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::ChinStretch,
            elapsed_ms: 560,
            variant: 2,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.head_dx.is_finite()
            && nan_p.head_dy.is_finite()
            && nan_p.head_tilt.is_finite()
            && (0.0..=1.0).contains(&nan_p.neck_stretch)
            && nan_p.body_dy.is_finite()
            && (0.65..=1.30).contains(&nan_p.body_squash)
            && nan_p.body_tilt.is_finite()
            && (-1.0..=1.0).contains(&nan_p.spine_arch)
    );

    let mut end_nan = Pose {
        head_dy: f32::NEG_INFINITY,
        head_tilt: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::ChinStretch,
            elapsed_ms: total,
            variant: 0,
        },
        &mut end_nan,
    );
    assert!(end_nan.head_dy.is_infinite() && end_nan.head_tilt.is_nan());
}
