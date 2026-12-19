//! 窗缘探望姿态与发呆歪头微动作（`HeadTilt`）有限性及触发回归测试。

use super::*;

#[test]
fn ledge_dangle_poses_modify_pose_and_stay_finite() {
    let mut runner = MicroRunner::new(1);
    for variant in 0..3 {
        let base = Pose::default();
        let mut pose = base;
        let active = ActiveMicro {
            id: MicroId::LedgeDangle,
            elapsed_ms: 500,
            variant,
        };
        apply_micro(active, &mut pose);
        assert!(pose.head_dx > base.head_dx && pose.head_dy > base.head_dy);
        assert!(pose.body_tilt > base.body_tilt && pose.head_dip == base.head_dip);
        assert!(pose.head_tilt.is_finite() && pose.tail_wag.is_finite());
        assert_eq!(pose.gaze_y, base.gaze_y, "视线应统一走 gaze_override");
        runner.detail_slot = Some(active);
        assert!(matches!(
            runner.gaze_override(false, 0.0),
            Some(crate::gaze::GazeOverride::Fixed(_, y)) if y > 0.5
        ));
    }
    // 变体 1 上下点头测距应在中段产生明显的垂直起伏。
    let sample_dy = |elapsed_ms| {
        let mut p = Pose::default();
        apply_micro(
            ActiveMicro {
                id: MicroId::LedgeDangle,
                elapsed_ms,
                variant: 1,
            },
            &mut p,
        );
        p.head_dy
    };
    assert!((sample_dy(560) - sample_dy(840)).abs() > 2.5);
}

#[test]
fn head_tilt_fires_away_from_ledge_and_stays_finite() {
    assert_eq!(MicroId::parse("head_tilt"), Some(MicroId::HeadTilt));
    let mut runner = MicroRunner::new(19);
    let mut cds = CooldownBook::new();
    let p = Personality::default();
    let n = Needs::default();
    let mut fires = 0;
    let mut now = 0;
    while now < 60_000 {
        now += 100;
        let ctx = MicroContext {
            host: Behavior::Idle,
            host_elapsed_ms: now + 5_000,
            now: MonoMs(now),
            dt_ms: 100,
            policy: AmbientPolicy::Normal,
            personality: &p,
            needs: &n,
            age_months: 12.0,
            activity: 0.0,
            recent_pet_60s: false,
            near_window_ledge: false,
            affect: crate::affect::Affect::default(),
        };
        let tick = runner.tick(&ctx, &mut cds);
        assert_ne!(tick.triggered_detail, Some(MicroId::LedgeDangle));
        if tick.triggered_detail == Some(MicroId::HeadTilt) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "离开窗缘后发呆歪头微动作应能正常触发");
    for variant in 0..3 {
        let base = Pose::default();
        let mut pose = base;
        apply_micro(
            ActiveMicro {
                id: MicroId::HeadTilt,
                elapsed_ms: 480,
                variant,
            },
            &mut pose,
        );
        assert!(pose.head_tilt.is_finite() && pose.tail_wag.is_finite());
        assert!(
            (pose.head_tilt - base.head_tilt).abs() > 0.5
                || (pose.tail_wag - base.tail_wag).abs() > 0.5
        );
    }
}
