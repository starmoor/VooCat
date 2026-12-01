//! `Pose` 参数净化、越界夹取与变体零偏移单元测试。

use super::*;

#[test]
fn sanitize_replaces_non_finite_with_defaults() {
    let p = Pose {
        body_dx: f32::NAN,
        gaze_y: f32::INFINITY,
        leg_dx: [1.0, f32::NAN, 2.0, f32::NEG_INFINITY],
        paw_lift: [f32::NAN, 3.0],
        head_tilt: 12.0,
        hind_antenna: f32::NAN,
        pupil_scale: f32::INFINITY,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!(p.body_dx, 0.0);
    assert_eq!(p.gaze_y, 0.0);
    assert_eq!(p.leg_dx, [1.0, 0.0, 2.0, 0.0]);
    assert_eq!(p.paw_lift, [0.0, 3.0]);
    assert_eq!(p.head_tilt, 12.0, "正常的值不动");
    assert_eq!(p.hind_antenna, 0.0);
    assert_eq!(p.pupil_scale, 1.0);
}

#[test]
fn sanitize_clamps() {
    let p = Pose {
        eye_open: 7.0,
        gaze_x: -3.0,
        hind_antenna: 2.0,
        pupil_scale: 9.0,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!(p.eye_open, 1.0);
    assert_eq!(p.gaze_x, -1.0);
    assert_eq!(p.hind_antenna, 1.0);
    assert_eq!(p.pupil_scale, 1.4);
}

#[test]
fn default_is_neutral() {
    let p = Pose::default();
    assert_eq!(p.body_squash, 1.0);
    assert_eq!(p.pupil_scale, 1.0);
    assert!(!p.flip);
}

#[test]
fn sanitize_clamps_all_kinematic_and_phase_fields() {
    let tau = std::f32::consts::TAU;
    let hi = Pose {
        body_dx: 1e5,
        body_dy: -1e5,
        head_dx: 999.0,
        head_dy: -999.0,
        head_tilt: 500.0,
        ear_l: 300.0,
        ear_r: -300.0,
        leg_dx: [500.0, -500.0, f32::NAN, f32::INFINITY],
        leg_lift: [500.0, -500.0, f32::NEG_INFINITY, 10.0],
        tail_lift: 400.0,
        tail_wag: -400.0,
        paw_lift: [999.0, -999.0],
        lick_phase: 100.0,
        dizzy_phase: -100.0,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!((hi.body_dx, hi.body_dy), (256.0, -256.0));
    assert_eq!((hi.head_dx, hi.head_dy), (128.0, -128.0));
    assert_eq!((hi.head_tilt, hi.ear_l, hi.ear_r), (90.0, 90.0, -90.0));
    assert_eq!(hi.leg_dx, [128.0, -128.0, 0.0, 0.0]);
    assert_eq!(hi.leg_lift, [128.0, -128.0, 0.0, 10.0]);
    assert_eq!((hi.tail_lift, hi.tail_wag), (120.0, -120.0));
    assert_eq!(hi.paw_lift, [128.0, -128.0]);
    assert!(hi.lick_phase.is_finite() && hi.lick_phase > 0.0 && hi.lick_phase < tau);
    assert!(hi.dizzy_phase.is_finite() && hi.dizzy_phase < 0.0 && hi.dizzy_phase > -tau);

    // 非有限相位归零，合法退场位移与全部变体采样零偏移。
    let nan_phase = Pose {
        lick_phase: f32::NAN,
        dizzy_phase: f32::NEG_INFINITY,
        body_dx: 172.0,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!((nan_phase.lick_phase, nan_phase.dizzy_phase), (0.0, 0.0));
    assert_eq!(nan_phase.body_dx, 172.0);
    for variant in PoseVariant::ALL {
        let span = variant.default_span_secs();
        for step in 0..=8 {
            let p = sample_pose_variant(variant, span * step as f32 / 8.0);
            assert_eq!(p.sanitized(), p, "{variant:?} step={step} 不应发生偏移");
        }
    }
}

#[test]
fn sanitize_clamps_stretch_fields() {
    let p = Pose {
        spine_stretch: 3.0,
        limb_stretch: -2.0,
        neck_stretch: f32::NAN,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!(p.spine_stretch, 1.0);
    assert_eq!(p.limb_stretch, 0.0);
    assert_eq!(p.neck_stretch, 0.0);

    let compressed = Pose {
        spine_stretch: -1.5,
        limb_stretch: 2.5,
        neck_stretch: 2.5,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!(compressed.spine_stretch, -0.35);
    assert_eq!(compressed.limb_stretch, 1.0);
    assert_eq!(compressed.neck_stretch, 1.0);
}
