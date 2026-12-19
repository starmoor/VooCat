//! ID-39 真实猫写生微动作 `LoafTuck` 规格、安静模式、情绪调制与姿态边界回归测试。

use super::*;

#[test]
fn loaf_tuck_parse_spec_quiet_affect_and_pose() {
    let total = assert_id39_spec(
        MicroId::LoafTuck,
        (17, "loaf_tuck"),
        18_000,
        0.04,
        (320, 960, 320),
        ChannelMask::PAWS
            .union(ChannelMask::BODY)
            .union(ChannelMask::EARS),
        109,
    );
    let (calm, joy, fear, anger) = (
        aff(MicroId::LoafTuck, 0.0, 0.0, 0.0),
        aff(MicroId::LoafTuck, 0.9, 0.0, 0.0),
        aff(MicroId::LoafTuck, 0.0, 0.8, 0.0),
        aff(MicroId::LoafTuck, 0.0, 0.0, 0.8),
    );
    assert_eq!(calm, 1.0);
    assert!(
        joy > calm && joy <= 2.0 && (0.35..calm).contains(&fear) && (0.35..calm).contains(&anger)
    );

    for variant in 0..3u8 {
        let base = Pose {
            eye_open: 1.0,
            paw_spread: 0.4,
            ..Pose::default()
        };
        for elapsed_ms in (0..=total).step_by(40).chain([u64::MAX]) {
            let mut p = base;
            apply_micro(
                ActiveMicro {
                    id: MicroId::LoafTuck,
                    elapsed_ms,
                    variant,
                },
                &mut p,
            );
            assert!(
                p.leg_dx[0].is_finite()
                    && p.leg_dx[1].is_finite()
                    && p.leg_lift[0].is_finite()
                    && p.leg_lift[1].is_finite()
                    && p.paw_lift[0].is_finite()
                    && p.paw_lift[1].is_finite()
                    && (0.0..=1.0).contains(&p.paw_spread)
                    && p.body_squash.is_finite()
                    && p.body_squash >= 0.65
                    && p.body_dy.is_finite()
                    && p.spine_arch.is_finite()
                    && p.ear_l.is_finite()
                    && p.ear_r.is_finite()
            );
            assert_eq!(
                (
                    p.tail_lift,
                    p.tail_wag,
                    p.eye_open,
                    p.head_dy,
                    p.head_tilt,
                    &p.leg_lift[2..],
                    &p.leg_dx[2..]
                ),
                (
                    base.tail_lift,
                    base.tail_wag,
                    base.eye_open,
                    base.head_dy,
                    base.head_tilt,
                    &base.leg_lift[2..],
                    &base.leg_dx[2..]
                )
            );
            if elapsed_ms == 0 || elapsed_ms >= total {
                assert_eq!(
                    (
                        p.leg_dx,
                        p.leg_lift,
                        p.paw_lift,
                        p.paw_spread,
                        p.body_squash,
                        p.body_dy,
                        p.spine_arch,
                        p.ear_l,
                        p.ear_r
                    ),
                    (
                        base.leg_dx,
                        base.leg_lift,
                        base.paw_lift,
                        base.paw_spread,
                        base.body_squash,
                        base.body_dy,
                        base.spine_arch,
                        base.ear_l,
                        base.ear_r
                    )
                );
            } else if (320..1280).contains(&elapsed_ms) {
                assert!(p.leg_dx[0] < base.leg_dx[0] && p.leg_dx[1] < base.leg_dx[1]);
                assert!(p.paw_lift[0] > base.paw_lift[0] && p.paw_lift[1] > base.paw_lift[1]);
                assert!(p.paw_spread < 1e-4 && p.body_squash < base.body_squash);
                assert!(p.body_dy > base.body_dy && p.spine_arch > base.spine_arch);
                assert!(p.ear_l < base.ear_l && p.ear_r > base.ear_r);
            }
        }
    }
    let mut nan_p = Pose {
        leg_dx: [f32::NAN, f32::INFINITY, 0.0, 0.0],
        leg_lift: [f32::NEG_INFINITY, f32::NAN, 0.0, 0.0],
        paw_lift: [f32::NAN, f32::INFINITY],
        paw_spread: f32::NAN,
        body_squash: f32::NAN,
        body_dy: f32::INFINITY,
        spine_arch: f32::NEG_INFINITY,
        ear_l: f32::NAN,
        ear_r: f32::INFINITY,
        ..Pose::default()
    };
    apply_micro(
        ActiveMicro {
            id: MicroId::LoafTuck,
            elapsed_ms: 800,
            variant: 1,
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
            && nan_p.body_squash.is_finite()
            && nan_p.body_squash >= 0.65
            && nan_p.body_dy.is_finite()
            && nan_p.spine_arch.is_finite()
            && nan_p.ear_l.is_finite()
            && nan_p.ear_r.is_finite()
    );
}
