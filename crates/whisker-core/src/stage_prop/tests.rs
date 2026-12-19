//! 舞台道具生命周期状态机与互动扩展道具写生姿态采样单元测试。

use super::*;

#[test]
fn enters_activates_and_exits_smoothly() {
    let mut st = StagePropState::new();
    assert_eq!(st.current(), None);

    let p1 = st.sync(Some((PropKind::DeskKeyboard, 0.4)), 110.0).unwrap();
    assert_eq!(p1.kind, PropKind::DeskKeyboard);
    assert!(matches!(p1.phase, PropPhase::Entering(u) if (u - 0.5).abs() < 0.01));
    assert!(st.is_animating());

    let p2 = st.sync(Some((PropKind::DeskKeyboard, 0.9)), 120.0).unwrap();
    assert_eq!(p2.phase, PropPhase::Active(0.9));
    assert!(!st.is_animating());

    let p3 = st.sync(None, 105.0).unwrap();
    assert!(matches!(p3.phase, PropPhase::Exiting(u) if (u - 0.5).abs() < 0.01));
    assert!(st.is_animating());

    assert_eq!(st.sync(None, 120.0), None);
    assert!(!st.is_animating());
}

#[test]
fn interrupt_mid_enter_reverses_into_exit() {
    let mut st = StagePropState::new();
    let _ = st.sync(Some((PropKind::Nest, 0.0)), 65.0); // Entering(0.25)
    st.interrupt();
    let cur = st.current().unwrap();
    assert!(matches!(cur.phase, PropPhase::Exiting(u) if (u - 0.75).abs() < 0.01));
    assert_eq!(st.sync(None, 80.0), None);
}

#[test]
fn reborrowing_during_exit_resumes_enter() {
    let mut st = StagePropState::new();
    let _ = st.sync(Some((PropKind::Blanket, 0.0)), 300.0); // snap to Active
    assert_eq!(st.current().unwrap().phase, PropPhase::Active(0.0));
    let _ = st.sync(None, 120.0); // Exiting(0.5)
    let resumed = st.sync(Some((PropKind::Blanket, 1.0)), 0.0).unwrap();
    assert!(matches!(resumed.phase, PropPhase::Entering(u) if (u - 0.5).abs() < 0.01));
}

#[test]
fn switching_props_exits_old_then_enters_new() {
    let mut st = StagePropState::new();
    let _ = st.sync(Some((PropKind::DeskKeyboard, 0.0)), 300.0);
    let mid = st.sync(Some((PropKind::Nest, 0.0)), 60.0).unwrap();
    assert_eq!(mid.kind, PropKind::DeskKeyboard);
    assert!(matches!(mid.phase, PropPhase::Exiting(_)));

    let switched = st.sync(Some((PropKind::Nest, 0.0)), 100.0).unwrap();
    assert_eq!(switched.kind, PropKind::Nest);
    assert!(matches!(switched.phase, PropPhase::Entering(_)));
}

#[test]
fn interactive_props_sample_valid_poses_and_lifecycle() {
    let kinds = [
        (PropKind::FoodBowl, Prop::FoodBowl),
        (PropKind::WaterBowl, Prop::WaterBowl),
        (PropKind::YarnBall, Prop::YarnBall),
        (PropKind::ScratchPost, Prop::ScratchPost),
        (PropKind::TreatFish, Prop::TreatFish),
        (PropKind::TreatTube, Prop::TreatTube),
    ];
    for (kind, prop) in kinds {
        assert_eq!(PropKind::from_prop(prop), Some(kind));
        assert!(kind.occupies(PropLayer::BehindCat));
        assert!(kind.occupies(PropLayer::InFrontOfCat));
        let (p0, param0) = sample_interactive_prop(kind, 0.1);
        let (p1, param1) = sample_interactive_prop(kind, 0.55);
        assert_eq!(p0.prop, prop);
        assert_eq!(p1.prop, prop);
        assert!(param0.is_finite() && param1.is_finite());
        assert_ne!(p0, p1, "{kind:?} 姿态应随时间变化");
    }
}

#[test]
fn peek_box_contract_param_codec_and_three_stages_are_consistent() {
    assert_eq!(PropKind::from_prop(Prop::PeekBox), Some(PropKind::PeekBox));
    assert!(!PropKind::PeekBox.is_depart());
    assert_eq!(PropKind::PeekBox.primary_layer(), PropLayer::InFrontOfCat);
    assert!(PropKind::PeekBox.occupies(PropLayer::BehindCat));
    assert!(PropKind::PeekBox.occupies(PropLayer::InFrontOfCat));
    assert!(!PropKind::PeekBox.occupies(PropLayer::Mid));

    for (stage, u) in [
        (PeekBoxStage::Hide, 0.25),
        (PeekBoxStage::Swat, 0.60),
        (PeekBoxStage::Pop, 0.85),
    ] {
        let encoded = encode_peek_box_param(stage, u);
        let (decoded_stage, decoded_u) = decode_peek_box_param(encoded);
        assert_eq!(decoded_stage, stage);
        assert!((decoded_u - u).abs() < 1e-3);
    }
    assert_eq!(decode_peek_box_param(f32::NAN), (PeekBoxStage::Hide, 0.0));
    assert_eq!(decode_peek_box_param(-5.0), (PeekBoxStage::Hide, 0.0));
    assert_eq!(decode_peek_box_param(9.0), (PeekBoxStage::Pop, 1.0));

    let (hide_pose, hide_param) = sample_peek_box(PeekBoxStage::Hide, 0.35);
    let (swat_pose, swat_param) = sample_peek_box(PeekBoxStage::Swat, 0.45);
    let (pop_pose, pop_param) = sample_peek_box(PeekBoxStage::Pop, 0.35);
    assert_eq!(hide_pose.prop, Prop::PeekBox);
    assert_eq!(decode_peek_box_param(hide_param).0, PeekBoxStage::Hide);
    assert_eq!(decode_peek_box_param(swat_param).0, PeekBoxStage::Swat);
    assert_eq!(decode_peek_box_param(pop_param).0, PeekBoxStage::Pop);
    assert!(
        pop_pose.body_dy < hide_pose.body_dy,
        "惊喜蹦出阶段猫身应明显高于箱内躲藏阶段"
    );
    assert_ne!(swat_pose, hide_pose);
}
