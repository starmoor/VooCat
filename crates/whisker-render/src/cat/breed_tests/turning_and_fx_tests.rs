//! 转身渲染保持毛色体型、极值夹紧、惊吓风火轮配色与腾空零影子残留测试。

use super::*;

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
