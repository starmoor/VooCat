//! 默认猫错峰转身连续性与跨零视线锁定单元测试。

use super::centroid_x;
use crate::cat::*;
use whisker_core::pose::BodyMode;

fn opaque_centroid_x(f: &Frame) -> f32 {
    let mut sum = 0u64;
    let mut n = 0u64;
    for y in 0..f.height {
        for x in 0..f.width {
            if f.is_opaque_at(x as i32, y as i32) {
                sum += x as u64;
                n += 1;
            }
        }
    }
    assert!(n > 0, "渲染帧不应全透明");
    sum as f32 / n as f32
}

#[test]
fn staggered_turn_is_continuous_without_sliver_collapse_or_snap() {
    let look = Look::orange();
    for mode in [BodyMode::Stand, BodyMode::Sit, BodyMode::Lie] {
        let base_pose = Pose {
            mode,
            collar: Collar::Bell,
            ..Pose::default()
        };
        // 同步扫过与头->躯干->尾错峰扫过（含两端稳态 ±1.0）
        for staggered in [false, true] {
            let steps = 40usize;
            let mut prev_cx: Option<f32> = None;
            let mut max_jump = 0.0f32;
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let yaw = 1.0 - 2.0 * t;
                let (head_yaw, body_yaw, tail_yaw) = if staggered {
                    let ease = |p: f32| {
                        let c = p.clamp(0.0, 1.0);
                        1.0 - 2.0 * (c * c * (3.0 - 2.0 * c))
                    };
                    (ease(t * 1.45), ease(t * 1.15 - 0.05), ease(t * 1.15 - 0.15))
                } else {
                    (yaw, yaw, yaw)
                };
                let mut rig = RigPose::from_pose(&Pose {
                    flip: s == steps,
                    ..base_pose
                });
                if s > 0 && s < steps {
                    rig.facing_scale = body_yaw;
                    rig.head_yaw = head_yaw;
                    rig.tail_yaw = tail_yaw;
                    rig.flip = body_yaw < 0.0;
                }
                let f = render_rig(&rig, &look, 1.0).expect("转身每一帧都应能正常绘制");
                let (l, t_b, r, b) = f.opaque_bounds().unwrap();
                let w = r - l + 1;
                let h = b - t_b + 1;
                assert!(
                    w >= 55 && h >= 55,
                    "{mode:?} staggered={staggered} step={s}: 轮廓压扁成纸片 ({w}x{h})"
                );
                let (hx, hy) = rig.head_in_canvas();
                assert!(
                    f.is_opaque_at(hx.round() as i32, hy.round() as i32),
                    "{mode:?} staggered={staggered} step={s}: 头部锚点 ({hx:.1},{hy:.1}) 脱节"
                );
                let cx = opaque_centroid_x(&f);
                if let Some(prev) = prev_cx {
                    max_jump = max_jump.max((cx - prev).abs());
                }
                prev_cx = Some(cx);
            }
            assert!(
                max_jump <= 4.5,
                "{mode:?} staggered={staggered}: 相邻帧重心 X 最大跳变过大 ({max_jump:.2}px)"
            );
        }
    }
}

#[test]
fn turning_gaze_stays_locked_in_screen_space_across_zero() {
    let look = Look::orange();
    for yaw in [0.4f32, 0.05, -0.05, -0.4] {
        let mut rig = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            gaze_x: 1.0,
            ..Pose::default()
        });
        rig.facing_scale = yaw;
        rig.head_yaw = yaw;
        rig.tail_yaw = yaw;
        rig.flip = yaw < 0.0;
        rig.gaze_x = if yaw < 0.0 { -1.0 } else { 1.0 };
        rig.gaze_screen_x = 1.0;
        let f_right = render_rig(&rig, &look, 1.0).unwrap();
        let off_right = centroid_x(&f_right, PUPIL_RGBA).unwrap()
            - centroid_x(&f_right, [255, 255, 255, 255]).unwrap();

        rig.gaze_x = -rig.gaze_x;
        rig.gaze_screen_x = -1.0;
        let f_left = render_rig(&rig, &look, 1.0).unwrap();
        let off_left = centroid_x(&f_left, PUPIL_RGBA).unwrap()
            - centroid_x(&f_left, [255, 255, 255, 255]).unwrap();

        assert!(
            off_right > off_left + 4.0,
            "yaw={yaw}: 跨零转身时瞳孔应持续朝屏幕目标侧看 (right={off_right:.2}, left={off_left:.2})"
        );
    }
}
