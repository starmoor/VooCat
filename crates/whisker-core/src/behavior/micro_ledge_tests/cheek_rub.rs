//! ID-39 蹭颊（`CheekRub`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn cheek_rub_parse_spec_mutex_affect_and_quiet() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[20], MicroId::CheekRub.index()),
        (25, MicroId::CheekRub, 20)
    );
    assert_eq!(MicroId::CheekRub.as_str(), "cheek_rub");
    for raw in ["cheek_rub", "cheek-rub", " CHEEK_RUB "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::CheekRub));
    }

    let s = MicroId::CheekRub.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1500, 18_000));
    assert!((s.base_rate_per_sec - 0.035).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        (200, 680, 240)
    );
    assert_eq!(
        s.channels,
        ChannelMask::HEAD
            .union(ChannelMask::EARS)
            .union(ChannelMask::EYES)
    );
    assert!(s.channels.intersects(MicroId::Sneeze.spec().channels));
    assert!(s.channels.intersects(MicroId::GroomPause.spec().channels));
    assert!(
        !s.channels.intersects(
            ChannelMask::BODY
                .union(ChannelMask::PAWS)
                .union(ChannelMask::TAIL)
        )
    );

    assert!(
        [Behavior::Idle, Behavior::Watch]
            .iter()
            .all(|&h| s.hosts.contains(h))
    );
    assert!(
        [
            Behavior::Walk,
            Behavior::Sleep,
            Behavior::Held,
            Behavior::Groom,
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::CheekRub)
    };
    let calm = aff(0.0, 0.0, 0.0);
    assert_eq!(calm, 1.0);
    assert!(calm < aff(0.3, 0.0, 0.0) && aff(0.3, 0.0, 0.0) < aff(0.9, 0.0, 0.0));
    assert!(aff(1.0, 0.0, 0.0) <= 2.0);
    assert!(aff(0.0, 0.8, 0.0) < aff(0.0, 0.3, 0.0) && aff(0.0, 0.3, 0.0) < calm);
    assert!(aff(0.0, 1.0, 0.0) >= 0.35);
    assert!(aff(0.0, 0.0, 0.8) < aff(0.0, 0.0, 0.3) && aff(0.0, 0.0, 0.3) < calm);
    assert!(aff(0.0, 0.0, 1.0) >= 0.35);

    let (mut runner, mut cds) = (MicroRunner::new(211), CooldownBook::new());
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::CheekRub) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 CheekRub 应允许在 Idle 正常触发");

    let (mut sleep_runner, mut sleep_cds) = (MicroRunner::new(211), CooldownBook::new());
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
            Some(MicroId::CheekRub)
        );
    }
}

#[test]
fn cheek_rub_envelope_pose_bounds_and_non_finite_guard() {
    let total = MicroId::CheekRub.spec().envelope.total_ms();
    assert_eq!(total, 1120);

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        let (mut min_tilt, mut max_tilt) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_dx, mut max_dx) = (f32::INFINITY, f32::NEG_INFINITY);
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::CheekRub,
                    elapsed_ms,
                    variant,
                },
                &mut pose,
            );
            assert!(
                pose.head_dx.is_finite()
                    && pose.head_dy.is_finite()
                    && pose.head_tilt.is_finite()
                    && pose.head_tilt.abs() <= 12.0
                    && pose.ear_l.is_finite()
                    && pose.ear_r.is_finite()
                    && (0.0..=1.0).contains(&pose.eye_open)
            );
            assert_eq!(
                (
                    pose.body_dy,
                    pose.body_squash,
                    pose.paw_lift,
                    pose.leg_lift,
                    pose.tail_lift,
                    pose.tail_wag,
                    pose.mouth_open,
                    pose.blush,
                ),
                (
                    base.body_dy,
                    base.body_squash,
                    base.paw_lift,
                    base.leg_lift,
                    base.tail_lift,
                    base.tail_wag,
                    base.mouth_open,
                    base.blush,
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (
                        pose.head_dx,
                        pose.head_dy,
                        pose.head_tilt,
                        pose.ear_l,
                        pose.ear_r,
                        pose.eye_open,
                    ),
                    (
                        base.head_dx,
                        base.head_dy,
                        base.head_tilt,
                        base.ear_l,
                        base.ear_r,
                        base.eye_open,
                    )
                );
            } else if (200..880).contains(&elapsed_ms) {
                assert!(pose.head_dy > base.head_dy);
                assert!(pose.ear_l < base.ear_l && pose.ear_r > base.ear_r);
                assert!(pose.eye_open <= 0.28 + 1e-6);
                if variant == 1 {
                    assert!(pose.head_dx < base.head_dx && pose.head_tilt < base.head_tilt);
                } else {
                    assert!(pose.head_dx > base.head_dx && pose.head_tilt > base.head_tilt);
                }
                min_tilt = min_tilt.min(pose.head_tilt);
                max_tilt = max_tilt.max(pose.head_tilt);
                min_dx = min_dx.min(pose.head_dx);
                max_dx = max_dx.max(pose.head_dx);
            }
        }
        assert!(
            max_tilt - min_tilt > 2.5 && max_dx - min_dx > 1.0,
            "hold 段应产生平滑克制的往复轻蹭 (variant={variant})"
        );
    }

    let mut closed = Pose {
        eye_open: 0.08,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::CheekRub,
            elapsed_ms: 540,
            variant: 0,
        },
        &mut closed,
    );
    assert!((closed.eye_open - 0.08).abs() < 1e-6);

    let mut nan_p = Pose {
        head_dx: f32::NAN,
        head_dy: f32::INFINITY,
        head_tilt: f32::NEG_INFINITY,
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        eye_open: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::CheekRub,
            elapsed_ms: 540,
            variant: 1,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.head_dx.is_finite()
            && nan_p.head_dy.is_finite()
            && nan_p.head_tilt.is_finite()
            && nan_p.ear_l.is_finite()
            && nan_p.ear_r.is_finite()
            && (0.0..=1.0).contains(&nan_p.eye_open)
    );
}
