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
