//! `RigBlender` 的非有限值防御、炸毛阻尼曲线、拉伸体积守恒与悬空链式滞后单元测试。

use super::*;

#[test]
fn blender_ignores_non_finite_impulse_and_dt() {
    let mut b = RigBlender::new();
    let target = RigPose::default();
    let _ = b.step_with_forces(target, 16.0, [0.0, 0.0]);
    b.apply_impulse(f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
    let out = b.step_with_forces(target, f32::NAN, [f32::NAN, 100.0]);
    assert!(out.head[0].is_finite() && out.head[1].is_finite());
    let out2 = b.step_with_forces(target, 16.0, [f32::NAN, f32::INFINITY]);
    assert!(out2.head[0].is_finite() && out2.pelvis[0].is_finite());
}

#[test]
fn fur_puff_decays_slower_than_it_puffs_up() {
    let mut up = RigBlender::new();
    let flat = RigPose::default();
    let puffed = RigPose {
        fur_puff: 1.0,
        ..Default::default()
    };
    let _ = up.step_with_forces(flat, 16.0, [0.0, 0.0]);
    let mut up_val = 0.0;
    for _ in 0..15 {
        up_val = up.step_with_forces(puffed, 16.0, [0.0, 0.0]).fur_puff;
    }

    let mut down = RigBlender::new();
    let _ = down.step_with_forces(puffed, 16.0, [0.0, 0.0]);
    let mut down_val = 1.0;
    for _ in 0..15 {
        down_val = down.step_with_forces(flat, 16.0, [0.0, 0.0]).fur_puff;
    }
    assert!(up_val > 0.85, "炸毛上升应足够快：up_val={up_val}");
    assert!(
        down_val > 0.45,
        "顺毛回落应明显慢于炸毛：down_val={down_val}"
    );
    assert!(1.0 - down_val < up_val * 0.65);
}

#[test]
fn stretch_fields_blend_smoothly_and_conserve_torso_volume() {
    let base = RigPose::from_pose(&Pose::default());
    let dart_pose = Pose {
        spine_stretch: 0.9,
        limb_stretch: 0.9,
        neck_stretch: 0.8,
        ..Pose::default()
    };
    let stretched = RigPose::from_pose(&dart_pose);
    let base_span = (base.chest[0] - base.pelvis[0]).hypot(base.chest[1] - base.pelvis[1]);
    let stretched_span =
        (stretched.chest[0] - stretched.pelvis[0]).hypot(stretched.chest[1] - stretched.pelvis[1]);
    assert!(
        stretched_span > base_span * 1.25,
        "脊柱应明显拉长：{stretched_span} vs {base_span}"
    );
    assert!(
        stretched.torso_belly_drop < base.torso_belly_drop,
        "体积守恒应使肚腩收细：{} vs {}",
        stretched.torso_belly_drop,
        base.torso_belly_drop
    );
    assert!(stretched.dart_intensity() > 0.7);

    let mut b = RigBlender::new();
    let _ = b.step(base, 16.0);
    let mid = b.step(stretched, 16.0);
    assert!(mid.spine_stretch > 0.0 && mid.spine_stretch < stretched.spine_stretch);
    assert!(b.is_settling(), "拉伸过渡中应保持 is_settling");
}

#[test]
fn dangling_chain_lag_hind_exceeds_front_and_tail_tip_trails_root() {
    let held = RigPose::from_pose(&Pose {
        dangle: 1.0,
        ..Pose::default()
    });
    let mut b = RigBlender::new();
    let _ = b.step(held, 16.0);

    let mut max_front_lag = 0.0f32;
    let mut max_hind_lag = 0.0f32;
    let mut peak_t1_frame = 0usize;
    let mut peak_t3_frame = 0usize;
    let mut peak_t1_dx = 0.0f32;
    let mut peak_t3_dx = 0.0f32;

    // 注入 10 帧横向加速脉冲后急停，观察次级滞后与回荡。
    for frame in 0..40 {
        let accel = if frame < 10 {
            [1400.0, 0.0]
        } else {
            [0.0, 0.0]
        };
        let out = b.step_with_forces(held, 16.0, accel);
        for i in 0..4 {
            assert!(out.legs[i].paw[0].is_finite() && out.legs[i].paw[1].is_finite());
            assert!(out.legs[i].knee[0].is_finite() && out.legs[i].knee[1].is_finite());
            let d = (out.legs[i].paw[0] - held.legs[i].paw[0])
                .hypot(out.legs[i].paw[1] - held.legs[i].paw[1]);
            assert!(d <= 52.5, "腿部关节不应超过防脱节钳制上限：{d}");
        }
        let front_lag = (out.legs[0].paw[0] - held.legs[0].paw[0]).abs();
        let hind_lag = (out.legs[2].paw[0] - held.legs[2].paw[0]).abs();
        max_front_lag = max_front_lag.max(front_lag);
        max_hind_lag = max_hind_lag.max(hind_lag);

        let t1_dx = (out.tail[1][0] - held.tail[1][0]).abs();
        let t3_dx = (out.tail[3][0] - held.tail[3][0]).abs();
        if t1_dx > peak_t1_dx {
            peak_t1_dx = t1_dx;
            peak_t1_frame = frame;
        }
        if t3_dx > peak_t3_dx {
            peak_t3_dx = t3_dx;
            peak_t3_frame = frame;
        }
        assert!(out.tail[3][0].is_finite() && out.tail[3][1].is_finite());
    }

    assert!(
        max_hind_lag > max_front_lag * 1.15,
        "后腿滞后摆幅({max_hind_lag})应明显大于前爪({max_front_lag})"
    );
    assert!(
        peak_t3_dx > peak_t1_dx * 1.5,
        "尾尖摆幅({peak_t3_dx})应显著大于尾根第一节({peak_t1_dx})"
    );
    assert!(
        peak_t3_frame > peak_t1_frame,
        "尾尖峰值帧({peak_t3_frame})应晚于尾根第一节({peak_t1_frame})"
    );
}
