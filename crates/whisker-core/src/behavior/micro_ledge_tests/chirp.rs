//! ID-39 看鸟咔哒/颤颚低鸣（`ChirpChatter`）微动作规格、安静模式、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn chirp_chatter_parse_spec_quiet_affect_and_pose() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[19], MicroId::ChirpChatter.index()),
        (26, MicroId::ChirpChatter, 19)
    );
    assert_eq!(MicroId::ChirpChatter.as_str(), "chirp_chatter");
    for raw in ["chirp_chatter", "chirp-chatter", " CHIRP_CHATTER "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::ChirpChatter));
    }
    let s = MicroId::ChirpChatter.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1400, 17_000));
    assert!((s.base_rate_per_sec - 0.035).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        (120, 600, 180)
    );
    assert_eq!(
        s.channels,
        ChannelMask::HEAD
            .union(ChannelMask::EARS)
            .union(ChannelMask::EYES)
    );
    assert!(
        [Behavior::Watch, Behavior::Idle]
            .iter()
            .all(|&h| s.hosts.contains(h))
    );
    assert!(
        [
            Behavior::Walk,
            Behavior::Sleep,
            Behavior::Held,
            Behavior::Groom
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::ChirpChatter)
    };
    let (calm, joy, fear, anger) = (
        aff(0.0, 0.0, 0.0),
        aff(0.9, 0.0, 0.0),
        aff(0.0, 0.8, 0.0),
        aff(0.0, 0.0, 0.8),
    );
    assert_eq!(calm, 1.0);
    assert!(
        joy > calm && joy <= 2.0 && (0.35..calm).contains(&fear) && (0.35..calm).contains(&anger)
    );

    let (mut runner, mut cds) = (MicroRunner::new(173), CooldownBook::new());
    let (p, n, mut fires, mut now) = (Personality::default(), Needs::default(), 0u32, 0u64);
    while now < 300_000 {
        now += 100;
        let ctx = MicroContext {
            host: Behavior::Watch,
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::ChirpChatter) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 ChirpChatter 应允许正常触发");

    let total = s.envelope.total_ms();
    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        let mut max_mouth = 0.0f32;
        let mut min_mouth = 1.0f32;
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::ChirpChatter,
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
                    && pose.ear_l.is_finite()
                    && pose.ear_r.is_finite()
                    && (0.5..=1.36).contains(&pose.pupil_scale)
                    && (-1.0..=1.0).contains(&pose.brow_press)
                    && (0.0..=1.0).contains(&pose.mouth_open)
            );
            assert_eq!(
                (
                    pose.body_dy,
                    pose.body_squash,
                    pose.paw_lift,
                    pose.leg_lift,
                    pose.tail_lift,
                    pose.tail_wag,
                    pose.eye_open
                ),
                (
                    base.body_dy,
                    base.body_squash,
                    base.paw_lift,
                    base.leg_lift,
                    base.tail_lift,
                    base.tail_wag,
                    base.eye_open
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (
                        pose.head_dx,
                        pose.head_dy,
                        pose.head_tilt,
                        pose.neck_stretch,
                        pose.ear_l,
                        pose.ear_r,
                        pose.pupil_scale,
                        pose.brow_press,
                        pose.mouth_open
                    ),
                    (
                        base.head_dx,
                        base.head_dy,
                        base.head_tilt,
                        base.neck_stretch,
                        base.ear_l,
                        base.ear_r,
                        base.pupil_scale,
                        base.brow_press,
                        base.mouth_open
                    )
                );
            } else if (120..720).contains(&elapsed_ms) {
                assert!(pose.head_dy < base.head_dy && pose.head_dx > base.head_dx);
                assert!(pose.neck_stretch > base.neck_stretch);
                assert!(pose.ear_l > base.ear_l && pose.ear_r < base.ear_r);
                assert!(pose.pupil_scale > base.pupil_scale && pose.brow_press < base.brow_press);
                assert!(pose.mouth_open >= 0.05 && pose.mouth_open <= 0.40);
                max_mouth = max_mouth.max(pose.mouth_open);
                min_mouth = min_mouth.min(pose.mouth_open);
            }
        }
        assert!(
            max_mouth - min_mouth > 0.12,
            "hold 段应产生明显颤颚开合脉冲 (variant={variant})"
        );
    }

    let mut yawning = Pose {
        mouth_open: 0.75,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::ChirpChatter,
            elapsed_ms: 400,
            variant: 0,
        },
        &mut yawning,
    );
    assert!((yawning.mouth_open - 0.75).abs() < 1e-6);

    let mut nan_p = Pose {
        head_dx: f32::NAN,
        head_dy: f32::INFINITY,
        head_tilt: f32::NEG_INFINITY,
        neck_stretch: f32::NAN,
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        pupil_scale: f32::NAN,
        brow_press: f32::INFINITY,
        mouth_open: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::ChirpChatter,
            elapsed_ms: 400,
            variant: 1,
        },
        &mut nan_p,
    );
    assert!(
        nan_p.head_dx.is_finite()
            && nan_p.head_dy.is_finite()
            && nan_p.head_tilt.is_finite()
            && (0.0..=1.0).contains(&nan_p.neck_stretch)
            && nan_p.ear_l.is_finite()
            && nan_p.ear_r.is_finite()
            && (0.5..=1.36).contains(&nan_p.pupil_scale)
            && (-1.0..=1.0).contains(&nan_p.brow_press)
            && (0.0..=1.0).contains(&nan_p.mouth_open)
    );
}
