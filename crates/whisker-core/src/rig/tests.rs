//! 2D 骨骼 IK 与 `RigBlender` 弹簧融合的单元测试。

use super::*;

#[test]
fn blender_smoothly_interpolates_across_body_modes_without_snap() {
    let mut blender = RigBlender::new();
    let stand = RigPose::from_pose(&Pose {
        mode: BodyMode::Stand,
        ..Pose::default()
    });
    let sit = RigPose::from_pose(&Pose {
        mode: BodyMode::Sit,
        ..Pose::default()
    });

    let r0 = blender.step(stand, 16.0);
    assert_eq!(r0.sit_blend, 0.0);

    // 切到 Sit 后第 1 帧应该在中间过渡，而不是瞬间跳到 1.0。
    let r1 = blender.step(sit, 16.0);
    assert!(
        r1.sit_blend > 0.01 && r1.sit_blend < 0.5,
        "sit_blend should transition smoothly, got {}",
        r1.sit_blend
    );
    assert!(
        r1.pelvis[1] > stand.pelvis[1] && r1.pelvis[1] < sit.pelvis[1],
        "pelvis y should blend between stand and sit"
    );

    // 持续推进 500ms 后应贴近坐姿目标。
    let mut r = r1;
    for _ in 0..30 {
        r = blender.step(sit, 16.0);
    }
    assert!(
        (r.sit_blend - 1.0).abs() < 0.02,
        "should settle near sit, got {}",
        r.sit_blend
    );
}

#[test]
fn facing_scale_turns_smoothly_without_instant_mirror() {
    let mut blender = RigBlender::new();
    let right = RigPose::from_pose(&Pose {
        flip: false,
        gaze_x: -0.8,
        ..Pose::default()
    });
    let left = RigPose::from_pose(&Pose {
        flip: true,
        gaze_x: -0.8,
        ..Pose::default()
    });
    let r0 = blender.step(right, 16.0);
    assert_eq!(r0.facing_scale, 1.0);
    assert!(!r0.is_turning());

    let r1 = blender.step(left, 16.0);
    assert!(
        r1.facing_scale < 0.99 && r1.facing_scale > -0.99,
        "turn should transition smoothly, got {}",
        r1.facing_scale
    );
    assert!(r1.is_turning());

    let mut r = r1;
    for tick in 1..50 {
        r = blender.step(left, 16.0);
        if tick == 8 {
            assert!(
                r.head_yaw < r.facing_scale && r.facing_scale < r.tail_yaw,
                "转身应满足头先动、躯干跟进、尾巴最后甩过来: head={}, body={}, tail={}",
                r.head_yaw,
                r.facing_scale,
                r.tail_yaw
            );
            assert!(
                (r.gaze_screen_x - (-0.8)).abs() < 0.05,
                "屏幕空间视线跨零不应跳变: {}",
                r.gaze_screen_x
            );
        }
    }
    assert!(
        (r.head_yaw - (-1.0)).abs() < 0.01
            && (r.facing_scale - (-1.0)).abs() < 0.01
            && (r.tail_yaw - (-1.0)).abs() < 0.03,
        "三段朝向应全部收敛到 -1.0: head={}, body={}, tail={}",
        r.head_yaw,
        r.facing_scale,
        r.tail_yaw
    );

    for _ in 0..40 {
        r = blender.step(left, 16.0);
    }
    assert!(!r.is_turning());
    assert!(!blender.is_settling());
    assert_eq!((r.head_yaw, r.facing_scale, r.tail_yaw), (-1.0, -1.0, -1.0));
}

#[test]
fn ragdoll_dangle_swings_limbs_under_drag_acceleration() {
    let mut blender = RigBlender::new();
    let dangle = RigPose::from_pose(&Pose {
        dangle: 1.0,
        ..Pose::default()
    });
    let r0 = blender.step(dangle, 16.0);
    // 向右猛拖窗口（+X 加速度）时，悬空垂腿与尾巴应向左（-X）反向甩动。
    let r1 = blender.step_with_forces(dangle, 16.0, [1500.0, 0.0]);
    let r2 = blender.step_with_forces(dangle, 16.0, [1500.0, 0.0]);
    assert!(
        r2.legs[0].paw[0] < r0.legs[0].paw[0] - 0.5,
        "dangling paw should lag behind drag: before={}, after={}",
        r0.legs[0].paw[0],
        r2.legs[0].paw[0]
    );
    assert!(
        r2.tail[3][0] < r0.tail[3][0] - 0.5,
        "dangling tail should lag behind drag: before={}, after={}",
        r0.tail[3][0],
        r2.tail[3][0]
    );
    assert!(r1.dangle > 0.9);
}

#[test]
fn hind_antenna_raises_near_hind_paw_high_above_pelvis() {
    let normal = RigPose::from_pose(&Pose {
        mode: BodyMode::Sit,
        hind_antenna: 0.0,
        ..Pose::default()
    });
    let antenna = RigPose::from_pose(&Pose {
        mode: BodyMode::Sit,
        hind_antenna: 1.0,
        head_dip: 0.8,
        tongue_out: 1.0,
        ..Pose::default()
    });
    assert!(antenna.legs[2].paw[1] < normal.legs[2].paw[1] - 80.0);
    assert!(antenna.legs[2].pad_vis > 0.9);
    assert!(antenna.legs[2].paw_spread > 0.8);
}

#[test]
fn expression_channels_sanitize_and_clamp_properly() {
    let def = Pose::default();
    assert_eq!(
        (def.brow_press, def.brow_tilt, def.lower_lid),
        (0.0, 0.0, 0.0)
    );

    let nan_pose = Pose {
        brow_press: f32::NAN,
        brow_tilt: f32::INFINITY,
        lower_lid: f32::NEG_INFINITY,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!(
        (nan_pose.brow_press, nan_pose.brow_tilt, nan_pose.lower_lid),
        (0.0, 0.0, 0.0)
    );

    let hi = Pose {
        brow_press: 3.5,
        brow_tilt: 4.0,
        lower_lid: 2.5,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!((hi.brow_press, hi.brow_tilt, hi.lower_lid), (1.0, 1.0, 1.0));

    let lo = Pose {
        brow_press: -5.0,
        brow_tilt: -2.0,
        lower_lid: -0.8,
        ..Pose::default()
    }
    .sanitized();
    assert_eq!(
        (lo.brow_press, lo.brow_tilt, lo.lower_lid),
        (-1.0, -1.0, 0.0)
    );

    let rig = RigPose::from_pose(&Pose {
        brow_press: 0.65,
        brow_tilt: -0.8,
        lower_lid: 0.5,
        ..Pose::default()
    });
    assert!((rig.brow_press - 0.65).abs() < 1e-6);
    assert!((rig.brow_tilt - (-0.8)).abs() < 1e-6);
    assert!((rig.lower_lid - 0.5).abs() < 1e-6);
}

#[test]
fn blender_smoothly_transitions_expression_channels_with_zero_default_drift() {
    let mut blender = RigBlender::new();
    let neutral = RigPose::from_pose(&Pose::default());
    let angry = RigPose::from_pose(&Pose {
        brow_press: 0.65,
        brow_tilt: 0.75,
        lower_lid: 0.4,
        ..Pose::default()
    });

    // 默认中性状态下连续多帧零漂移且不触发 settling。
    let _ = blender.step(neutral, 16.0);
    for _ in 0..5 {
        let r = blender.step(neutral, 16.0);
        assert_eq!((r.brow_press, r.brow_tilt, r.lower_lid), (0.0, 0.0, 0.0));
        assert!(!blender.is_settling());
    }

    // 切到压眉目标后第 1 帧处于平滑过渡中，不瞬间跳变，且 is_settling 为真。
    let r1 = blender.step(angry, 16.0);
    assert!(r1.brow_press > 0.05 && r1.brow_press < angry.brow_press);
    assert!(r1.brow_tilt > 0.05 && r1.brow_tilt < angry.brow_tilt);
    assert!(r1.lower_lid > 0.05 && r1.lower_lid < angry.lower_lid);
    assert!(blender.is_settling());

    // 推进约 640ms（40 帧）后应收敛到目标并停止 settling。
    let mut settled = r1;
    for _ in 0..40 {
        settled = blender.step(angry, 16.0);
        assert!((-1.0..=1.0).contains(&settled.brow_press));
        assert!((-1.0..=1.0).contains(&settled.brow_tilt));
        assert!((0.0..=1.0).contains(&settled.lower_lid));
    }
    assert!((settled.brow_press - angry.brow_press).abs() < 0.005);
    assert!((settled.brow_tilt - angry.brow_tilt).abs() < 0.005);
    assert!((settled.lower_lid - angry.lower_lid).abs() < 0.005);
    assert!(!blender.is_settling());
}
