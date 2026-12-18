//! ID-39 探嗅张须（`WhiskerSplay`）微动作规格、安静模式、情绪调制与姿态边界回归测试。

use crate::affect::Affect;

use super::*;

#[test]
fn whisker_splay_parse_spec_quiet_affect_and_pose() {
    assert_eq!(
        (MICRO_COUNT, MicroId::ALL[18], MicroId::WhiskerSplay.index()),
        (23, MicroId::WhiskerSplay, 18)
    );
    assert_eq!(MicroId::WhiskerSplay.as_str(), "whisker_splay");
    for raw in ["whisker_splay", "whisker-splay", " WHISKER_SPLAY "] {
        assert_eq!(MicroId::parse(raw), Some(MicroId::WhiskerSplay));
    }
    let s = MicroId::WhiskerSplay.spec();
    assert_eq!(
        (s.group, s.blend),
        (MicroGroup::Detail, BlendMode::Additive)
    );
    assert!(s.speech.is_none() && s.allow_in_quiet);
    assert_eq!((s.min_host_elapsed_ms, s.cooldown_ms), (1400, 16_000));
    assert!((s.base_rate_per_sec - 0.04).abs() < 1e-6);
    assert_eq!(
        (
            s.envelope.attack_ms,
            s.envelope.hold_ms,
            s.envelope.release_ms
        ),
        (160, 560, 220)
    );
    assert_eq!(
        s.channels,
        ChannelMask::HEAD
            .union(ChannelMask::EARS)
            .union(ChannelMask::EYES)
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
            Behavior::Groom
        ]
        .iter()
        .all(|&h| !s.hosts.contains(h))
    );

    let aff = |joy, fear, anger| {
        modulate::micro_affect_factor(Affect { joy, fear, anger }, MicroId::WhiskerSplay)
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

    let (mut runner, mut cds) = (MicroRunner::new(131), CooldownBook::new());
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
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::WhiskerSplay) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 WhiskerSplay 应允许正常触发");

    let total = s.envelope.total_ms();
    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            ..Pose::default()
        };
        for elapsed_ms in (0..=total).step_by(20).chain([u64::MAX]) {
            let mut pose = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::WhiskerSplay,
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
                    && (0.0..=1.0).contains(&pose.eye_open)
            );
            assert_eq!(
                (
                    pose.body_dy,
                    pose.body_squash,
                    pose.paw_lift,
                    pose.leg_lift,
                    pose.tail_lift,
                    pose.tail_wag
                ),
                (
                    base.body_dy,
                    base.body_squash,
                    base.paw_lift,
                    base.leg_lift,
                    base.tail_lift,
                    base.tail_wag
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
                        pose.eye_open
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
                        base.eye_open
                    )
                );
            } else if (160..720).contains(&elapsed_ms) {
                assert!(pose.head_dx > base.head_dx && pose.neck_stretch > base.neck_stretch);
                assert!(pose.ear_l > base.ear_l && pose.ear_r < base.ear_r);
                assert!(pose.pupil_scale > base.pupil_scale && pose.brow_press < base.brow_press);
                assert!(pose.eye_open < 1.0 && pose.eye_open >= 0.85);
            }
        }
    }

    let mut squint = Pose {
        eye_open: 0.4,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::WhiskerSplay,
            elapsed_ms: 400,
            variant: 0,
        },
        &mut squint,
    );
    assert!((squint.eye_open - 0.4).abs() < 1e-6);

    let mut nan_p = Pose {
        head_dx: f32::NAN,
        head_dy: f32::INFINITY,
        head_tilt: f32::NEG_INFINITY,
        neck_stretch: f32::NAN,
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        pupil_scale: f32::NAN,
        brow_press: f32::INFINITY,
        eye_open: f32::NAN,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::WhiskerSplay,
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
            && (0.0..=1.0).contains(&nan_p.eye_open)
    );
}
