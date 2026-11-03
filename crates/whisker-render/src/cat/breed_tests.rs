//! 品种毛色图鉴、体型视觉缩放与年龄成长外观的零裁切与像素可区分测试。

use whisker_core::{
    pose::{BodyMode, Pose},
    rig::{DEFAULT_WEIGHT, Physique, RigPose},
    stage_prop::{PropKind, StageProp, sample_interactive_prop},
    stats::{BREEDS, Breed, DEFAULT_AGE_MONTHS},
};

use super::*;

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
fn turning_preserves_physique_breed_markings_puff_and_non_nest_props() {
    let turning_base = || {
        let mut rig = RigPose::from_pose(&Pose::default());
        rig.facing_scale = 0.55;
        rig.head_yaw = 0.45;
        rig.tail_yaw = 0.65;
        assert!(rig.is_turning());
        rig
    };
    let orange = Look::orange();
    let base_img = render_rig(&turning_base(), &orange, 1.0).unwrap().rgba;

    let mut scaled = turning_base();
    scaled.physique = Physique::from_profile(3.0, DEFAULT_WEIGHT);
    assert_ne!(render_rig(&scaled, &orange, 1.0).unwrap().rgba, base_img);

    let mut chubby = turning_base();
    chubby.physique.cheek_chub = 4.0;
    assert_ne!(render_rig(&chubby, &orange, 1.0).unwrap().rgba, base_img);

    let mut senior = turning_base();
    senior.physique.senior_silver = 1.0;
    assert_ne!(render_rig(&senior, &orange, 1.0).unwrap().rgba, base_img);

    let mut puff_mid = turning_base();
    puff_mid.fur_puff = 0.60;
    let mut puff_high = turning_base();
    puff_high.fur_puff = 1.0;
    assert_ne!(
        render_rig(&puff_mid, &orange, 1.0).unwrap().rgba,
        render_rig(&puff_high, &orange, 1.0).unwrap().rgba
    );

    let mut with_bowl = turning_base();
    with_bowl.stage_prop = Some(StageProp::active(PropKind::FoodBowl, 0.5));
    assert_ne!(render_rig(&with_bowl, &orange, 1.0).unwrap().rgba, base_img);

    // 同色板仅切换花纹模式：躯干斑纹与耳色在转身路径应呈现可见差异。
    for look in BREEDS
        .into_iter()
        .map(Look::from_breed)
        .filter(|l| matches!(l.pattern, CoatPattern::Bicolor | CoatPattern::Calico))
    {
        let solid = Look {
            pattern: CoatPattern::Solid,
            ..look
        };
        assert_ne!(
            render_rig(&turning_base(), &look, 1.0).unwrap().rgba,
            render_rig(&turning_base(), &solid, 1.0).unwrap().rgba
        );
    }

    // 惊吓炸毛头刺计入 cheek_chub（宽脸颊外扩）。
    let mut slim_puff = turning_base();
    slim_puff.fur_puff = 1.0;
    let mut wide_puff = slim_puff;
    wide_puff.physique.cheek_chub = 4.0;
    let spike_frame = |r: &RigPose| {
        let mut cv = Canvas::new(CANVAS, CANVAS, 1.0).unwrap();
        panic::draw_spiky_head_fur(&mut cv, r, &orange, Transform::identity());
        cv.into_frame().opaque_bounds().unwrap()
    };
    let sb = spike_frame(&slim_puff);
    let wb = spike_frame(&wide_puff);
    assert!(wb.0 < sb.0 && wb.2 > sb.2, "{sb:?} vs {wb:?}");

    // 老年银眉与 ClassicTabby M 纹外侧弯眉随 head_yaw 偏移。
    let contour = head::head_contour_path_with_chub(0.0, 0.0).unwrap();
    let mark_frame = |look: &Look, yaw: f32, silver: f32| {
        let mut cv = Canvas::new(CANVAS, CANVAS, 1.0).unwrap();
        coat::draw_breed_head_markings(&mut cv, &contour, Transform::identity(), yaw, look, silver);
        cv.into_frame().rgba
    };
    assert_ne!(
        mark_frame(&orange, 1.0, 1.0),
        mark_frame(&orange, -1.0, 1.0)
    );
    let classic = Look {
        pattern: CoatPattern::ClassicTabby,
        ..orange
    };
    assert_ne!(
        mark_frame(&classic, 1.0, 0.0),
        mark_frame(&classic, -1.0, 0.0)
    );

    // 全部 8 个品种在转身中点均不裁切且非空。
    for breed in BREEDS {
        let f = render_rig(&turning_base(), &Look::from_breed(breed), 1.0).unwrap();
        let d = f.diagnostics();
        assert!(!d.empty && !d.is_clipped, "{breed:?} 转身渲染异常：{d:?}");
    }
}

#[test]
fn finite_rig_clamps_extremes_and_panic_fx_follows_look() {
    let mut rig = RigPose {
        pelvis: [1e6, -1e6],
        chest: [f32::NAN, f32::INFINITY],
        head_tilt: 900.0,
        ear_l: 400.0,
        ear_r: -400.0,
        torso_belly_drop: 1e5,
        torso_back_arch: -1e5,
        lick_phase: 50.0,
        dizzy_phase: -50.0,
        ..RigPose::default()
    };
    rig.legs[0].paw = [-1e5, 1e5];
    rig.tail[3] = [1e5, f32::NEG_INFINITY];
    let clean = finite_rig(rig);
    let tau = std::f32::consts::TAU;
    assert_eq!(clean.pelvis, [512.0, -512.0]);
    assert!(clean.chest[0].is_finite() && clean.chest[1].is_finite());
    assert_eq!(
        (clean.head_tilt, clean.ear_l, clean.ear_r),
        (180.0, 90.0, -90.0)
    );
    assert_eq!(
        (clean.torso_belly_drop, clean.torso_back_arch),
        (512.0, -512.0)
    );
    assert_eq!(clean.legs[0].paw, [-512.0, 512.0]);
    assert!(clean.tail[3][0] == 512.0 && clean.tail[3][1].is_finite());
    assert!(clean.lick_phase > 0.0 && clean.lick_phase < tau);
    assert!(clean.dizzy_phase < 0.0 && clean.dizzy_phase > -tau);

    // 惊吓狂奔风火轮单独绘制时随 look.fur/stripe/outline 变色。
    let mut run = RigPose::from_pose(&Pose::default());
    run.panic_run = 1.0;
    let draw_fx = |look: &Look| {
        let mut cv = Canvas::new(CANVAS, CANVAS, 1.0).unwrap();
        draw_panic_run_fx(&mut cv, &run, look, Transform::identity());
        cv.into_frame().rgba
    };
    assert_ne!(
        draw_fx(&Look::orange()),
        draw_fx(&Look::from_breed(Breed::BritishShorthair))
    );
}

#[test]
fn airborne_jump_stretch_renders_clean_with_zero_ground_shadow() {
    let look = Look::orange();
    let phases = [
        (
            "crouch",
            Pose {
                spine_stretch: -0.24,
                body_squash: 0.80,
                body_dy: 6.0,
                ground_alpha: 0.0,
                ..Pose::default()
            },
        ),
        (
            "launch",
            Pose {
                spine_stretch: 0.80,
                limb_stretch: 0.85,
                neck_stretch: 0.55,
                body_tilt: -26.0,
                leg_dx: [22.0, 19.0, -22.0, -19.0],
                leg_lift: [12.0, 10.0, 8.0, 6.0],
                ground_alpha: 0.0,
                ..Pose::default()
            },
        ),
        (
            "dive",
            Pose {
                spine_stretch: 0.65,
                limb_stretch: 0.70,
                body_tilt: 24.0,
                leg_dx: [20.0, 17.0, -18.0, -15.0],
                leg_lift: [6.0, 5.0, 10.0, 9.0],
                ground_alpha: 0.0,
                ..Pose::default()
            },
        ),
    ];
    for (label, pose) in phases {
        let rig = RigPose::from_pose(&pose);
        let f = render_rig(&rig, &look, 1.0).unwrap();
        assert!(f.opaque_bounds().is_some(), "{label} 不应为空帧");
        // ground_alpha <= 0.01 时，独立地面/阴影层必须完全透明（空中零影子残留）。
        let mut fx_cv = Canvas::new(CANVAS, CANVAS, 1.0).unwrap();
        fx::draw_ground_fx(&mut fx_cv, &rig, (0.0, 0.0));
        assert!(
            fx_cv.into_frame().opaque_bounds().is_none(),
            "{label} ground_alpha=0.0 时地面与阴影层应完全为空"
        );
    }
}
