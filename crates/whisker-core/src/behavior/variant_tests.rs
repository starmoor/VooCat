//! `ID-40` 第二步：9 个高频动作确定性双变体接入与 `started_at = MonoMs(0)` 零回归单元测试。

use super::*;
use crate::pose::{PoseVariant, sample_pose_variant};

fn sample_at_started(
    behavior: Behavior,
    started_ms: u64,
    elapsed_ms: u64,
    flip: bool,
) -> (bool, Pose) {
    let mut state = BehaviorState::new(Point::new(0, 0), 7);
    state.current = behavior;
    state.facing_left = flip;
    state.runner.active = ActiveAction {
        behavior,
        started: Some(MonoMs(started_ms)),
        deadline: Some(MonoMs(started_ms + 5000)),
        phase: (elapsed_ms as f32 / 1000.0) * 3.0,
        on_fail: StepFail::Abort,
        payload: match behavior {
            Behavior::Held => ActionPayload::Held { struggled: false },
            _ => ActionPayload::None,
        },
    };
    let second = state.use_second_variant();
    let base = Pose {
        flip,
        ..Pose::default()
    };
    let pose = state.pose(MonoMs(started_ms + elapsed_ms), &base);
    (second, pose)
}

const VARIANT_CASES: [(Behavior, PoseVariant); 9] = [
    (Behavior::Stretch, PoseVariant::StretchBow),
    (Behavior::Sleep, PoseVariant::SleepLoaf),
    (Behavior::Yawn, PoseVariant::YawnBig),
    (Behavior::Nuzzle, PoseVariant::PetNuzzle),
    (Behavior::Knead, PoseVariant::KneadBliss),
    (Behavior::Watch, PoseVariant::WatchCrouch),
    (Behavior::Greet, PoseVariant::GreetBlink),
    (Behavior::Type, PoseVariant::TypeSleepy),
    (Behavior::Held, PoseVariant::HeldLong),
];

#[test]
fn started_zero_always_selects_primary_pose_for_zero_snapshot_regression() {
    for (behavior, variant) in VARIANT_CASES {
        let elapsed_ms = (variant.default_preview_t() * 1000.0).round() as u64;
        let (second, pose) = sample_at_started(behavior, 0, elapsed_ms, false);
        assert!(!second, "{behavior:?} 在 started_at=0 时必须走主姿态");
        let preview = sample_preview_pose(
            behavior,
            match behavior {
                Behavior::Held => ActionPayload::Held { struggled: false },
                _ => ActionPayload::None,
            },
            elapsed_ms as f32 / 1000.0,
            (elapsed_ms as f32 / 1000.0) * 3.0,
            5000,
            None,
        );
        assert_eq!(
            pose, preview,
            "{behavior:?} 在 started_at=0 时应与主姿态完全一致"
        );
    }
}

#[test]
fn all_nine_behaviors_hit_both_primary_and_second_variant_across_timestamps() {
    for (behavior, variant) in VARIANT_CASES {
        let elapsed_ms = (variant.default_preview_t() * 1000.0).round() as u64;
        let mut primary: Option<Pose> = None;
        let mut secondary: Option<Pose> = None;

        for started_ms in (100..=3200).step_by(100) {
            let (is_second, pose) = sample_at_started(behavior, started_ms, elapsed_ms, false);
            assert_eq!(
                pose.sanitized(),
                pose,
                "{behavior:?} started={started_ms} 姿态应全部字段有限合法"
            );
            if is_second {
                secondary.get_or_insert(pose);
            } else {
                primary.get_or_insert(pose);
            }
            if primary.is_some() && secondary.is_some() {
                break;
            }
        }

        let p1 = primary.unwrap_or_else(|| panic!("{behavior:?} 应能命中主姿态"));
        let p2 = secondary.unwrap_or_else(|| panic!("{behavior:?} 应能命中第二变体 {variant:?}"));
        assert_ne!(
            p1, p2,
            "{behavior:?} 主姿态与第二变体 {variant:?} 应存在明确差异"
        );

        // 验证第二变体与 `sample_pose_variant` 一致并保留道具/地面阴影/朝向约束。
        let raw_v = sample_pose_variant(variant, elapsed_ms as f32 / 1000.0);
        assert_eq!(p2.mode, raw_v.mode, "{behavior:?} mode 应与变体一致");
        if behavior == Behavior::Held {
            assert_eq!(p2.ground_alpha, 0.0, "HeldLong 悬空必须严格无地面阴影");
            assert_eq!(p2.landing_dust, 0.0);
            assert!(p2.dangle >= 0.80, "HeldLong 应保持高悬空垂坠");
        }
        if behavior == Behavior::Sleep {
            assert_eq!(p2.prop, Prop::Nest, "Sleep 变体仍应保留窝道具");
            assert_eq!(p2.eye_open, 0.0, "Sleep 变体仍应闭眼");
        }
        if behavior == Behavior::Nuzzle {
            assert_eq!(p2.blush, 1.0, "Nuzzle 变体仍应保持满腮红");
        }
    }
}

#[test]
fn second_variant_preserves_flip_and_mirrors_local_gaze() {
    // 找一个命中第二变体的非零时间戳
    let second_ts = (100..=2000)
        .step_by(100)
        .find(|&ms| sample_at_started(Behavior::Watch, ms, 550, false).0)
        .expect("应能找到命中第二变体的时间戳");

    let (_, right) = sample_at_started(Behavior::Watch, second_ts, 550, false);
    let (_, left) = sample_at_started(Behavior::Watch, second_ts, 550, true);
    assert!(!right.flip && left.flip);
    assert!(
        (right.gaze_x + left.gaze_x).abs() < 1e-5 && right.gaze_x > 0.5,
        "WatchCrouch 朝左时局部前视 gaze_x 应正确取反：right={}, left={}",
        right.gaze_x,
        left.gaze_x
    );
}
