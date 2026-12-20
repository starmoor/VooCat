//! 自然鼠标逗猫神态微调（4 档 `HandPlayReaction` + 隐私/勿扰门控）与 2x DPI 小花盆/暖绒猫窝构图边界回归单测（R114）。

use super::*;

fn engagement_snap(active: bool, reaction: HandPlayReaction) -> EngagementSnapshot {
    EngagementSnapshot {
        engagement_willingness: 0.72,
        playfulness: 0.78,
        mood_score: 0.75,
        lively_norm: 0.80,
        curious_norm: 0.85,
        affectionate_norm: 0.65,
        hand_play_reaction: reaction,
        hand_play_active: active,
        stationary_lock: false,
    }
}

fn assert_rig_finite(rig: &RigPose) {
    assert!(rig.pupil_scale.is_finite());
    assert!(rig.ear_l.is_finite() && rig.ear_r.is_finite());
    assert!(rig.head_tilt.is_finite());
    assert!(rig.eye_open.is_finite());
    assert!(rig.brow_press.is_finite());
    assert!(rig.legs[0].paw[1].is_finite());
    assert!(rig.legs[0].paw_spread.is_finite());
}

#[test]
fn hand_play_expression_maps_all_four_reactions_and_keeps_ignore_none_zero_diff() {
    let base = RigPose::from_pose(&Pose::default());
    let now = MonoMs(12_345);

    // 1. None / Ignore / 未激活：严格 0-diff
    for (active, reaction) in [
        (false, HandPlayReaction::None),
        (false, HandPlayReaction::TiltWatch),
        (false, HandPlayReaction::PawSwipe),
        (true, HandPlayReaction::None),
        (true, HandPlayReaction::Ignore),
    ] {
        let out = apply_hand_play_expression_from_snapshot(
            &base,
            engagement_snap(active, reaction),
            CoverPhase::Off,
            false,
            now,
        );
        assert_eq!(out, base, "非激活或 Ignore/None 必须保持零侵入 0-diff");
    }

    // 2. TiltWatch：微扩瞳、耳尖前倾、轻微好奇歪头，全部数值有限
    let tilt = apply_hand_play_expression_from_snapshot(
        &base,
        engagement_snap(true, HandPlayReaction::TiltWatch),
        CoverPhase::Off,
        false,
        now,
    );
    assert_rig_finite(&tilt);
    assert!(tilt.pupil_scale > base.pupil_scale);
    assert!(tilt.ear_l > base.ear_l && tilt.ear_r > base.ear_r);
    assert!(tilt.head_tilt > base.head_tilt);
    assert_eq!(tilt.legs[0].paw[1], base.legs[0].paw[1]);

    // 3. PawSwipe：更明显扩瞳与耳尖聚焦，伴随轻巧前爪微抬与爪尖微张
    let swipe = apply_hand_play_expression_from_snapshot(
        &base,
        engagement_snap(true, HandPlayReaction::PawSwipe),
        CoverPhase::Off,
        false,
        now,
    );
    assert_rig_finite(&swipe);
    assert!(swipe.pupil_scale > tilt.pupil_scale);
    assert!(swipe.ear_l > tilt.ear_l && swipe.ear_r > tilt.ear_r);
    assert!(swipe.legs[0].paw[1] <= base.legs[0].paw[1]);
    assert!(swipe.legs[0].paw_spread > base.legs[0].paw_spread);

    // 4. 勿扰与隐私捂眼门控：一律严格回退 0-diff
    for (cover, dnd) in [
        (CoverPhase::Off, true),
        (CoverPhase::Covering, false),
        (CoverPhase::Peeking, false),
        (CoverPhase::Lowering, false),
    ] {
        for reaction in [HandPlayReaction::TiltWatch, HandPlayReaction::PawSwipe] {
            let gated = apply_hand_play_expression_from_snapshot(
                &base,
                engagement_snap(true, reaction),
                cover,
                dnd,
                now,
            );
            assert_eq!(gated, base, "勿扰或捂眼门控下不得叠加逗猫微表情");
        }
    }

    // 5. 异常非有限骨骼字段注入时兜底恢复有限值
    let mut dirty = base;
    dirty.pupil_scale = f32::NAN;
    dirty.head_tilt = f32::INFINITY;
    dirty.legs[0].paw[1] = f32::NEG_INFINITY;
    let sanitized = apply_hand_play_expression_from_snapshot(
        &dirty,
        engagement_snap(true, HandPlayReaction::PawSwipe),
        CoverPhase::Off,
        false,
        now,
    );
    assert_rig_finite(&sanitized);
}

#[test]
fn desk_plant_and_cozy_nest_stay_unclipped_at_2x_dpi_and_clear_cat_torso() {
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::orange();

    // 1. 桌面小花盆：中央偏移自动轻推至猫脚旁，避免遮挡躯干/脸部
    let center_snap = PlantSnapshot {
        active: true,
        stage: PlantStage::Blooming,
        waterings: 12,
        sway_phase: 0.35,
        anchor_offset_px: (0.0, 0.0),
        watered_pulse: 0.85,
    };
    let plant_ov = desk_plant_overlay_from_snapshot(center_snap).unwrap();
    assert_eq!(plant_ov.offset_px, (-44.0, 0.0));

    let plant_scene = scene::render_rig_with_extended_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        2.0,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        None,
        Some(scene::ExtendedActivityOverlay {
            desk_plant: Some(plant_ov),
            ..Default::default()
        }),
    )
    .unwrap();
    let plant_diag = plant_scene.frame.diagnostics();
    assert!(
        !plant_diag.is_clipped,
        "2x DPI 下小花盆盛开态不得发生边缘裁切"
    );

    // 2. 暖绒猫窝空窝极限偏置（±48px）夹紧至 [72, 120]，在 2x DPI 下双侧零裁切
    for anchor_dx in [-96, 96] {
        let status = NestStatus {
            placed: true,
            anchor_x: anchor_dx,
            occupied: false,
            cozy_progress: 0.0,
        };
        let nest_ov =
            cozy_nest_overlay_from_status(status, Point::new(0, 0), MonoMs(1_500), 2.0).unwrap();
        assert!(
            (72.0..=120.0).contains(&nest_ov.style.center.0),
            "空猫窝中心应夹紧在安全区 [72, 120]: {:?}",
            nest_ov.style.center
        );
        let nest_scene = scene::render_rig_with_extended_overlays(
            &rig,
            &look,
            None,
            None,
            None,
            2.0,
            &[],
            scene::ShadowStyle::Dark,
            None,
            None,
            None,
            None,
            None,
            Some(scene::ExtendedActivityOverlay {
                cozy_nest: Some(nest_ov),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(
            !nest_scene.frame.diagnostics().is_clipped,
            "2x DPI 下空猫窝极限偏置不得裁切: anchor_dx={anchor_dx}"
        );
    }

    // 3. 暖绒猫窝蜷睡包裹态在 2x DPI 下自然居中且零裁切
    let occ_ov = cozy_nest_overlay_from_status(
        NestStatus {
            placed: true,
            anchor_x: 0,
            occupied: true,
            cozy_progress: 0.9,
        },
        Point::new(0, 0),
        MonoMs(2_400),
        2.0,
    )
    .unwrap();
    let occ_scene = scene::render_rig_with_extended_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        2.0,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        None,
        Some(scene::ExtendedActivityOverlay {
            cozy_nest: Some(occ_ov),
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(
        !occ_scene.frame.diagnostics().is_clipped,
        "2x DPI 下猫窝蜷睡包裹态不得发生边缘裁切"
    );
}
