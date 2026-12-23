//! 品种毛色图鉴、体型视觉缩放与年龄成长外观的零裁切与像素可区分测试。

use whisker_core::{
    pose::{BodyMode, Pose},
    rig::{DEFAULT_WEIGHT, Physique, RigPose},
    stage_prop::{PropKind, StageProp, sample_interactive_prop},
    stats::{BREEDS, Breed, DEFAULT_AGE_MONTHS},
};

use super::*;

#[path = "breed_tests/turning_and_fx_tests.rs"]
mod turning_and_fx_tests;

#[test]
fn all_eight_breeds_render_unclipped_and_pairwise_distinct() {
    let pose = Pose::default();
    let mut frames = Vec::with_capacity(BREEDS.len());
    for breed in BREEDS {
        let look = Look::from_breed(breed);
        for flip in [false, true] {
            let p = Pose { flip, ..pose };
            let f = render(&p, &look, 1.0).unwrap();
            let diag = f.diagnostics();
            assert!(!diag.empty, "{breed:?} flip={flip} 不应为空帧");
            assert!(
                !diag.is_clipped,
                "{breed:?} flip={flip} 在 192×192 画布内裁切：{:?}",
                diag.opaque_bounds
            );
            if !flip {
                frames.push((breed, f.rgba));
            }
        }
    }
    assert_eq!(Look::from_breed(Breed::OrangeTabby), Look::orange());
    for i in 0..frames.len() {
        for j in (i + 1)..frames.len() {
            assert_ne!(
                frames[i].1, frames[j].1,
                "{:?} 与 {:?} 渲染像素应当可区分",
                frames[i].0, frames[j].0
            );
        }
    }
}

#[test]
fn default_profile_is_byte_identical_to_orange_baseline() {
    let pose = Pose::default();
    let base = render(&pose, &Look::orange(), 1.0).unwrap();
    let rig = RigPose::from_pose_with_physique(
        &pose,
        Physique::from_profile(DEFAULT_AGE_MONTHS, DEFAULT_WEIGHT),
    );
    let derived = render_rig(&rig, &Look::from_breed(Breed::OrangeTabby), 1.0).unwrap();
    assert_eq!(base.rgba, derived.rgba);
}

#[test]
fn physique_variants_render_unclipped_and_distinct_across_modes_and_props() {
    let profiles = [
        ("kitten", Physique::from_profile(3.0, DEFAULT_WEIGHT)),
        (
            "adult",
            Physique::from_profile(DEFAULT_AGE_MONTHS, DEFAULT_WEIGHT),
        ),
        ("slim", Physique::from_profile(24.0, 5.0)),
        ("chubby", Physique::from_profile(24.0, 92.0)),
        ("senior", Physique::from_profile(180.0, DEFAULT_WEIGHT)),
    ];
    let look = Look::orange();
    let mut stand_frames = Vec::new();
    for (name, phys) in profiles {
        for mode in [BodyMode::Stand, BodyMode::Sit, BodyMode::Lie] {
            let pose = Pose {
                mode,
                body_dx: if mode == BodyMode::Lie { -10.0 } else { 0.0 },
                ..Pose::default()
            };
            let rig = RigPose::from_pose_with_physique(&pose, phys);
            let f = render_rig(&rig, &look, 1.0).unwrap();
            let diag = f.diagnostics();
            assert!(!diag.empty, "{name}/{mode:?} 不应为空");
            assert!(
                !diag.is_clipped,
                "{name}/{mode:?} 裁切：{:?}",
                diag.opaque_bounds
            );
            if mode == BodyMode::Stand {
                stand_frames.push((name, f.rgba));
            }
        }
        for kind in [PropKind::FoodBowl, PropKind::ScratchPost] {
            let (pose, param) = sample_interactive_prop(kind, 0.45);
            let mut rig = RigPose::from_pose_with_physique(&pose, phys);
            rig.stage_prop = Some(StageProp::active(kind, param));
            let f = render_rig(&rig, &look, 1.0).unwrap();
            let diag = f.diagnostics();
            assert!(
                !diag.is_clipped,
                "{name}/{kind:?} 道具组合裁切：{:?}",
                diag.opaque_bounds
            );
        }
    }
    for i in 0..stand_frames.len() {
        for j in (i + 1)..stand_frames.len() {
            assert_ne!(
                stand_frames[i].1, stand_frames[j].1,
                "体型/年龄档位 {} 与 {} 渲染像素应当有差异",
                stand_frames[i].0, stand_frames[j].0
            );
        }
    }
}

#[test]
fn pounce_all_phases_render_unclipped_and_lift_all_paws() {
    use whisker_core::behavior::{ActionPayload, Behavior, sample_preview_pose};

    let look = Look::orange();
    let rest_rig = RigPose::from_pose(&Pose::default());
    let rest_paw_y: [f32; 4] = std::array::from_fn(|i| rest_rig.legs[i].paw[1]);
    let mut max_lift = [0.0f32; 4];

    for step in 0..=16 {
        let t = 0.80 * (step as f32) / 16.0;
        let pose = sample_preview_pose(Behavior::Pounce, ActionPayload::None, t, 0.0, 800, None);
        let rig = RigPose::from_pose(&pose);
        for i in 0..4 {
            assert!(rig.legs[i].paw[1].is_finite(), "t={t} leg={i} 非有限");
            max_lift[i] = max_lift[i].max(rest_paw_y[i] - rig.legs[i].paw[1]);
        }
        for flip in [false, true] {
            let p = Pose { flip, ..pose };
            let f = render(&p, &look, 1.0).unwrap();
            let diag = f.diagnostics();
            assert!(!diag.empty, "pounce t={t} flip={flip} 不应为空");
            assert!(
                !diag.is_clipped,
                "pounce t={t} flip={flip} 在 192×192 画布内裁切：{:?}",
                diag.opaque_bounds
            );
        }
    }
    // 腾空顶点四爪均应明显离地（此前后腿仅抬起 ~6.7px 易显得脚未离地）。
    assert!(max_lift[0] > 20.0 && max_lift[1] > 18.0, "{max_lift:?}");
    assert!(max_lift[2] > 15.0 && max_lift[3] > 14.0, "{max_lift:?}");
}

#[test]
fn second_pose_variants_render_unclipped_and_distinct_from_base() {
    use whisker_core::{
        behavior::{ActionPayload, Behavior, sample_preview_pose},
        pose::{PoseVariant, sample_pose_variant},
    };

    let look = Look::orange();
    let cases = [
        (
            "stretch-bow",
            PoseVariant::StretchBow,
            sample_preview_pose(
                Behavior::Stretch,
                ActionPayload::None,
                0.65,
                0.0,
                1300,
                None,
            ),
        ),
        (
            "sleep-loaf",
            PoseVariant::SleepLoaf,
            sample_preview_pose(Behavior::Sleep, ActionPayload::None, 0.80, 0.0, 0, None),
        ),
        (
            "yawn-big",
            PoseVariant::YawnBig,
            sample_preview_pose(Behavior::Yawn, ActionPayload::None, 0.70, 0.0, 1400, None),
        ),
        (
            "pet-nuzzle",
            PoseVariant::PetNuzzle,
            sample_preview_pose(Behavior::Nuzzle, ActionPayload::None, 0.65, 0.0, 0, None),
        ),
        (
            "knead-bliss",
            PoseVariant::KneadBliss,
            sample_preview_pose(Behavior::Knead, ActionPayload::None, 0.80, 2.72, 0, None),
        ),
        (
            "watch-crouch",
            PoseVariant::WatchCrouch,
            sample_preview_pose(Behavior::Watch, ActionPayload::None, 0.55, 0.0, 0, None),
        ),
        (
            "greet-blink",
            PoseVariant::GreetBlink,
            sample_preview_pose(Behavior::Greet, ActionPayload::None, 1.40, 0.0, 0, None),
        ),
        (
            "type-sleepy",
            PoseVariant::TypeSleepy,
            sample_preview_pose(Behavior::Type, ActionPayload::None, 0.45, 6.3, 0, None),
        ),
        (
            "held-long",
            PoseVariant::HeldLong,
            sample_preview_pose(
                Behavior::Held,
                ActionPayload::Held { struggled: false },
                0.0,
                0.0,
                5000,
                None,
            ),
        ),
    ];
    for (name, variant, base_pose) in cases {
        let span = variant.default_span_secs();
        for step in 0..=8 {
            let t = span * (step as f32) / 8.0;
            let pose = sample_pose_variant(variant, t);
            for flip in [false, true] {
                let f = render(&Pose { flip, ..pose }, &look, 1.0).unwrap();
                let diag = f.diagnostics();
                assert!(!diag.empty, "{name} t={t} flip={flip} 不应为空");
                assert!(
                    !diag.is_clipped,
                    "{name} t={t} flip={flip} 在 192×192 画布内裁切：{:?}",
                    diag.opaque_bounds
                );
            }
        }
        let peak = render(
            &sample_pose_variant(variant, variant.default_preview_t()),
            &look,
            1.0,
        )
        .unwrap();
        let base = render(&base_pose, &look, 1.0).unwrap();
        assert_ne!(peak.rgba, base.rgba, "{name} 与基础姿态渲染像素应当有差异");
    }
}

#[test]
fn muscle_physique_variants_render_distinct_and_unclipped_at_1x_and_2x_dpi() {
    let look = Look::orange();
    let muscular = Physique::from_body(24.0, 30.0, 95.0);
    let standard = Physique::from_profile(24.0, DEFAULT_WEIGHT);
    let slender = Physique::from_body(24.0, 30.0, 5.0);

    let variants = [
        ("muscular", muscular),
        ("standard", standard),
        ("slender", slender),
    ];

    for scale in [1.0f32, 2.0f32] {
        for mode in [BodyMode::Stand, BodyMode::Sit, BodyMode::Lie] {
            let pose = Pose {
                mode,
                body_dx: if mode == BodyMode::Lie { -10.0 } else { 0.0 },
                ..Pose::default()
            };
            let mut rendered = Vec::with_capacity(variants.len());
            for (name, phys) in variants {
                let rig = RigPose::from_pose_with_physique(&pose, phys);
                let frame = render_rig(&rig, &look, scale).unwrap();
                let diag = frame.diagnostics();
                assert!(!diag.empty, "{name}/{mode:?}@{scale}x 不应为空");
                assert!(
                    !diag.is_clipped,
                    "{name}/{mode:?}@{scale}x 发生边缘裁切：{:?}",
                    diag.opaque_bounds
                );
                rendered.push((name, frame.rgba));
            }
            for i in 0..rendered.len() {
                for j in (i + 1)..rendered.len() {
                    let diff_pixels = rendered[i]
                        .1
                        .chunks_exact(4)
                        .zip(rendered[j].1.chunks_exact(4))
                        .filter(|(a, b)| a != b)
                        .count();
                    assert!(
                        diff_pixels > 0,
                        "{} 与 {} 在 {mode:?}@{scale}x 下应产生可见轮廓差异",
                        rendered[i].0,
                        rendered[j].0
                    );
                }
            }
        }
    }
}
