//! 行为主动作姿态与第二变体、下跳视差、下落平衡及预览采样单元测试。

use super::*;
use crate::{
    pose::{PoseVariant, sample_pose_variant},
    terrain::{JumpKind, SurfaceId},
};

fn make_jump_pose(kind: JumpKind, phase: JumpPhase, phase_ms: u64) -> Pose {
    let plan = JumpPlan {
        kind,
        target: SurfaceId::WorkFloor(0),
        target_seg: 0,
        takeoff_x: 300,
        land_foot: Point::new(420, 900),
    };
    let jump = JumpState {
        plan,
        phase,
        phase_ms,
        phase_dur_ms: 400,
        arc: None,
        takeoff_surface: SurfaceId::WindowTop { id: 1, pid: 1 },
    };
    sample_preview_pose(Behavior::Jump, ActionPayload::Jump(jump), 0.0, 0.0, 0, None)
}

#[test]
fn jump_down_anticipation_adds_restrained_head_parallax_bob() {
    let up_q1 = make_jump_pose(JumpKind::JumpUp, JumpPhase::Anticipation, 50);
    let down_q1 = make_jump_pose(JumpKind::JumpDown, JumpPhase::Anticipation, 50);
    let down_q3 = make_jump_pose(JumpKind::JumpDown, JumpPhase::Anticipation, 150);
    let down_end = make_jump_pose(JumpKind::JumpDown, JumpPhase::Anticipation, 390);

    // 下跳蓄力波峰与波谷存在克制的上下视差微摆，且盯向下落点。
    assert!(down_q1.head_dy > down_q3.head_dy + 1.5);
    assert!((down_q1.head_dy - down_q3.head_dy) < 6.0);
    assert!(down_q1.gaze_y > 0.65 && down_q3.gaze_y > 0.55);
    assert!(down_q1.head_tilt > up_q1.head_tilt);
    // 起跳临近收尾（u >= 0.96）时微摆收敛锁定，仅保留稳定低头盯落点。
    assert!(down_end.gaze_y >= 0.70);

    // 上跳与飞行阶段不受影响。
    let up_flight = make_jump_pose(JumpKind::JumpUp, JumpPhase::Flight, 120);
    let down_flight = make_jump_pose(JumpKind::JumpDown, JumpPhase::Flight, 120);
    assert_eq!(up_flight.head_dy, down_flight.head_dy);
    assert_eq!(up_flight.head_tilt, down_flight.head_tilt);
}

#[test]
fn second_pose_variants_distinct_from_base_and_handle_non_finite_time() {
    let stretch_base = sample_preview_pose(
        Behavior::Stretch,
        ActionPayload::None,
        0.65,
        0.0,
        1300,
        None,
    );
    let stretch_bow = sample_pose_variant(PoseVariant::StretchBow, 0.80);
    assert!(stretch_bow.body_tilt > stretch_base.body_tilt + 6.0);
    assert!(stretch_bow.leg_dx[0] > stretch_base.leg_dx[0] + 10.0);
    assert_eq!(stretch_bow.leg_lift, [0.0; 4]);

    let sleep_base = sample_preview_pose(Behavior::Sleep, ActionPayload::None, 0.80, 0.0, 0, None);
    let sleep_loaf = sample_pose_variant(PoseVariant::SleepLoaf, 0.80);
    assert_eq!(sleep_loaf.mode, BodyMode::Lie);
    assert_eq!(sleep_loaf.prop, Prop::None);
    assert_ne!(sleep_loaf.prop, sleep_base.prop);
    assert!(sleep_loaf.leg_dx[0] < -10.0);
    assert!(sleep_loaf.fur_puff <= 0.50);

    let yawn_base = sample_preview_pose(Behavior::Yawn, ActionPayload::None, 0.70, 0.0, 1400, None);
    let yawn_big = sample_pose_variant(PoseVariant::YawnBig, 0.80);
    assert!(yawn_big.head_tilt < yawn_base.head_tilt - 5.0);
    assert!(yawn_big.mouth_open >= 0.94);
    assert!(yawn_big.tongue_out >= 0.85);
    assert_eq!(yawn_base.tongue_out, 0.0);

    let nuzzle_base =
        sample_preview_pose(Behavior::Nuzzle, ActionPayload::None, 0.65, 0.0, 0, None);
    let pet_nuzzle = sample_pose_variant(PoseVariant::PetNuzzle, 0.65);
    assert_eq!(pet_nuzzle.mode, BodyMode::Sit);
    assert_ne!(pet_nuzzle.mode, nuzzle_base.mode);
    assert!(pet_nuzzle.eye_open < 0.12 && pet_nuzzle.blush > 0.8);

    let knead_base = sample_preview_pose(Behavior::Knead, ActionPayload::None, 0.60, 2.0, 0, None);
    let knead_bliss = sample_pose_variant(PoseVariant::KneadBliss, 0.60);
    assert_eq!(knead_bliss.prop, Prop::Blanket);
    assert!(knead_bliss.eye_open < 0.12 && knead_bliss.eye_open < knead_base.eye_open);
    assert!(knead_bliss.paw_lift[0] > 6.0);

    let watch_base = sample_preview_pose(Behavior::Watch, ActionPayload::None, 0.55, 0.0, 0, None);
    let watch_crouch = sample_pose_variant(PoseVariant::WatchCrouch, 0.55);
    assert_eq!(watch_crouch.mode, BodyMode::Stand);
    assert_ne!(watch_crouch.mode, watch_base.mode);
    assert!(watch_crouch.pupil_scale > watch_base.pupil_scale);
    assert!(watch_crouch.body_squash < 0.85 && watch_crouch.leg_dx[0] < 0.0);

    let greet_base = sample_preview_pose(Behavior::Greet, ActionPayload::None, 1.40, 0.0, 0, None);
    let greet_blink = sample_pose_variant(PoseVariant::GreetBlink, 1.40);
    let greet_open = sample_pose_variant(PoseVariant::GreetBlink, 0.0);
    assert_eq!(greet_blink.mode, BodyMode::Stand);
    assert_eq!(greet_blink.emotion, Emotion::Happy);
    assert!(greet_blink.eye_open < 0.12 && greet_open.eye_open > 0.95);
    assert!(greet_blink.tail_lift > greet_base.tail_lift);

    let type_base = sample_preview_pose(Behavior::Type, ActionPayload::None, 0.45, 6.3, 0, None);
    let type_sleepy = sample_pose_variant(PoseVariant::TypeSleepy, 1.60);
    assert_eq!(type_sleepy.prop, Prop::Keyboard);
    assert_eq!(type_sleepy.emotion, Emotion::Sleepy);
    assert!(type_sleepy.eye_open > 0.12 && type_sleepy.eye_open < 0.35);
    assert!(type_sleepy.head_tilt > type_base.head_tilt);

    let held_base = sample_preview_pose(
        Behavior::Held,
        ActionPayload::Held { struggled: false },
        0.0,
        0.0,
        5000,
        None,
    );
    let held_long = sample_pose_variant(PoseVariant::HeldLong, 0.70);
    assert!(held_long.dangle >= 0.80 && held_long.body_squash > held_base.body_squash + 0.30);
    assert!(held_long.body_squash <= 1.5 && held_long.eye_open < held_base.eye_open);

    for v in PoseVariant::ALL {
        assert_eq!(
            sample_pose_variant(v, f32::NAN),
            sample_pose_variant(v, 0.0)
        );
        assert_eq!(sample_pose_variant(v, -2.5), sample_pose_variant(v, 0.0));
        for step in 0..=8 {
            let t = v.default_span_secs() * (step as f32) / 8.0;
            let p = sample_pose_variant(v, t);
            assert_eq!(p, p.sanitized(), "{v:?} t={t} 应满足合法数值范围");
            assert!(p.body_dx.is_finite() && p.head_tilt.is_finite());
        }
    }
}

#[test]
fn drop_airborne_extends_limbs_and_wags_tail_for_balance_without_dangle() {
    let held = sample_preview_pose(
        Behavior::Held,
        ActionPayload::Held { struggled: false },
        0.2,
        0.0,
        0,
        None,
    );
    assert_eq!(held.dangle, 1.0);

    let drop_a = sample_preview_pose(
        Behavior::Drop,
        ActionPayload::Drop {
            vx: 0.0,
            vy: 180.0,
            start_y: 400,
            from_struggle: false,
            landing_ms: None,
            impact: 0.7,
        },
        0.05,
        0.0,
        0,
        None,
    );
    let drop_b = sample_preview_pose(
        Behavior::Drop,
        ActionPayload::Drop {
            vx: 0.0,
            vy: 260.0,
            start_y: 400,
            from_struggle: false,
            landing_ms: None,
            impact: 0.7,
        },
        0.20,
        0.0,
        0,
        None,
    );
    for p in [drop_a, drop_b] {
        assert_eq!(p.dangle, 0.0);
        assert!(p.leg_dx[0] > 10.0 && p.leg_dx[2] < -10.0);
        assert!(p.paw_spread >= 0.85);
        assert!(p.tail_lift >= 30.0);
        assert_eq!(p.ground_alpha, 0.0);
        assert_eq!(p, p.sanitized());
    }
    assert!((drop_a.tail_wag - drop_b.tail_wag).abs() > 20.0);

    let land = sample_preview_pose(
        Behavior::Drop,
        ActionPayload::Drop {
            vx: 0.0,
            vy: 0.0,
            start_y: 400,
            from_struggle: false,
            landing_ms: Some(DROP_LANDING_MS / 2),
            impact: 0.85,
        },
        0.2,
        0.0,
        0,
        None,
    );
    assert_eq!(land.dangle, 0.0);
    assert!(land.body_squash < 0.85 && land.spine_stretch < -0.05);
}
