//! 微动作数值健壮性（INV-A10）、梦中踢腿 IK、镜像视线符号与亚像素行走回归测试。

use super::{
    super::state::{ActionPayload as Payload, PlanStep, StepFail, WalkPurpose},
    *,
};

#[test]
fn inv_a10_nan_and_inf_rates_are_zeroed_and_poses_stay_finite() {
    let mut runner = MicroRunner::new(9);
    let bad = [
        (MicroId::Sneeze, f32::NAN),
        (MicroId::Stumble, f32::INFINITY),
        (MicroId::TailGlance, f32::NEG_INFINITY),
        (MicroId::EarTwitch, -10.0),
    ];
    for _ in 0..500 {
        assert!(runner.sample_candidates(&bad, 0.25).is_none());
    }
    assert!(
        runner
            .sample_candidates(&[(MicroId::EarTwitch, 100.0)], f64::NAN)
            .is_none()
    );

    // 所有 9 个微动作的曲线输出在全生命周期内均保持有限。
    for id in MicroId::ALL {
        let total = id.spec().envelope.total_ms();
        for variant in 0..3u8 {
            for frac in [0.0f32, 0.25, 0.5, 0.8, 1.0] {
                runner.clear();
                runner.expressive_slot = Some(ActiveMicro {
                    id,
                    elapsed_ms: (total as f32 * frac) as u64,
                    variant,
                });
                let mut pose = Pose::default();
                runner.apply(&mut pose);
                assert!(pose.head_tilt.is_finite());
                assert!(pose.body_squash.is_finite());
                assert!(pose.ear_l.is_finite());
                assert!(pose.ear_r.is_finite());
                assert!(pose.tail_wag.is_finite());
                assert!(pose.sanitized().body_squash.is_finite());
            }
        }
    }
}

#[test]
fn dream_kick_moves_paws_in_lie_ik() {
    use crate::{pose::BodyMode, rig::RigPose};

    let base = Pose {
        mode: BodyMode::Lie,
        ..Pose::default()
    };
    let rig_base = RigPose::from_pose(&base);
    let mut kicked_front = base;
    let mut runner = MicroRunner::new(1);
    // total_ms = 700，sin(u * 4π) 的首个峰值落在 u = 1/8（约 88ms；175ms 恰好是过零点）。
    runner.expressive_slot = Some(ActiveMicro {
        id: MicroId::DreamKick,
        elapsed_ms: 88,
        variant: 0,
    });
    runner.apply(&mut kicked_front);
    let rig_front = RigPose::from_pose(&kicked_front);
    let moved_front = (0..2).any(|i| {
        (rig_front.legs[i].paw[0] - rig_base.legs[i].paw[0]).abs() > 0.01
            || (rig_front.legs[i].paw[1] - rig_base.legs[i].paw[1]).abs() > 0.01
    });
    assert!(moved_front, "DreamKick variant 0 应在 Lie IK 下带动前爪");

    let mut kicked_hind = base;
    runner.expressive_slot = Some(ActiveMicro {
        id: MicroId::DreamKick,
        elapsed_ms: 88,
        variant: 1,
    });
    runner.apply(&mut kicked_hind);
    let rig_hind = RigPose::from_pose(&kicked_hind);
    let moved_hind = (2..4).any(|i| {
        (rig_hind.legs[i].paw[0] - rig_base.legs[i].paw[0]).abs() > 0.01
            || (rig_hind.legs[i].paw[1] - rig_base.legs[i].paw[1]).abs() > 0.01
    });
    assert!(moved_hind, "DreamKick variant 1 应在 Lie IK 下带动后爪");
}

#[test]
fn flipped_tail_glance_and_groom_pause_keep_local_gaze_sign() {
    use crate::rig::RigPose;

    let mut b = BehaviorState::new(Point::new(400, 752), 3);
    b.facing_left = true;
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::TailGlance,
        elapsed_ms: 300,
        variant: 0,
    });
    assert_eq!(
        b.gaze_override(MonoMs(300)),
        GazeOverride::Fixed(0.88, 0.35)
    );
    let mut pose = Pose {
        flip: true,
        ..Pose::default()
    };
    b.micros.apply(&mut pose);
    assert!((pose.gaze_x - 0.88).abs() < 1e-4);
    assert!(
        RigPose::from_pose(&pose).gaze_x < 0.0,
        "回头看尾局部视线应为负"
    );

    // 竖腿舔毛中段（hind_antenna > 0.15）RigPose 不再二次取反，GroomPause 保持正值 +0.82。
    b.runner.active.started = Some(MonoMs(0));
    b.runner.active.deadline = Some(MonoMs(5000));
    b.runner.active.payload = Payload::Groom {
        style: super::super::GroomStyle::HindLeg,
    };
    b.micros.expressive_slot = Some(ActiveMicro {
        id: MicroId::GroomPause,
        elapsed_ms: 300,
        variant: 0,
    });
    assert_eq!(
        b.gaze_override(MonoMs(1000)),
        GazeOverride::Fixed(0.82, -0.10)
    );
    // 淡入末端（hind_antenna <= 0.15）须与 pose 同步取反为 -0.82。
    assert_eq!(
        b.gaze_override(MonoMs(20)),
        GazeOverride::Fixed(-0.82, -0.10)
    );
}

#[test]
fn subpixel_walk_accumulates_remainder_and_moves_at_low_scale() {
    let perception = Perception::new();
    let work = Rect::new(0, 0, 1920, 1040);
    let win = Rect::new(0, 0, 48, 72);
    let y = super::super::floor_y(&work, &win);
    let mut b = BehaviorState::new(Point::new(100, y), 5);
    let terrain = crate::terrain::TerrainMap::new(0, work, win, 0.25);
    let mut x = 100;
    let ctx_at = |x: i32| Context {
        perception: &perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window: Rect::new(x, y, win.w, win.h),
        work,
        scale: 0.25,
        peers: &[],
        terrain: &terrain,
        support: Some(crate::terrain::SurfaceId::WorkFloor(0)),
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: crate::terrain::JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: super::super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::super::WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    };
    // scale=0.25, dt=16ms -> 单拍位移 85 * 0.25 * 0.016 = 0.34px < 0.5px。
    let c0 = ctx_at(x);
    b.enter_step(
        PlanStep::new(
            Behavior::Walk,
            Payload::walk(Point::new(140, y), WalkPurpose::Wander),
            StepFail::Abort,
        ),
        MonoMs(0),
        &c0,
    );
    for i in 1..=200u64 {
        let c = ctx_at(x);
        let out = b.tick(MonoMs(i * 16), 16, &c);
        if let Some(p) = out.move_to {
            x = p.x;
        }
        if b.current != Behavior::Walk {
            break;
        }
    }
    assert!(x > 120, "亚像素余数累积后应稳步前进，当前 x={x}");
}

#[test]
fn start_drag_clears_pending_quiet_blocks_interest_and_micro_clamps_dt() {
    use crate::{apps::Category, perceive::WindowInfo};

    let mut b = BehaviorState::new(Point::new(400, 752), 17);
    b.runner.pending = Some(super::super::ActionRequest::new(
        Behavior::Stretch,
        MonoMs(100),
    ));
    let _ = b.runner.plan.push(PlanStep::new(
        Behavior::Yawn,
        Payload::None,
        StepFail::Abort,
    ));
    b.start_drag(Some(MonoMs(150)));
    assert!(b.runner.pending.is_none());
    assert!(b.runner.plan.is_empty());

    // Quiet 模式下靠近光标不攒兴趣。
    b.cancel_physical(MonoMs(200));
    let mut p = Perception::new();
    p.input_available = true;
    p.cursor = Some(Point::new(500, 820));
    p.cursor_speed = 900.0;
    p.windows.push(WindowInfo {
        id: 1,
        pid: 1,
        rect: Rect::new(0, 0, 1920, 1080),
        title: "fs".into(),
        app: "fs.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: true,
    });
    let terrain = crate::terrain::TerrainMap::new(
        0,
        Rect::new(0, 0, 1920, 1040),
        Rect::new(0, 0, 192, 288),
        1.0,
    );
    let c = Context {
        perception: &p,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window: Rect::new(400, 752, 192, 288),
        work: Rect::new(0, 0, 1920, 1040),
        scale: 1.0,
        peers: &[],
        terrain: &terrain,
        support: None,
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: crate::terrain::JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: super::super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::super::WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    };
    for i in 1..=30u64 {
        b.tick(MonoMs(200 + i * 50), 50, &c);
    }
    assert_eq!(b.interest, 0.0);
    assert_eq!(b.near_cursor_ms, 0);

    // MicroRunner 单拍 dt_ms 钳制到 250ms。
    let mut runner = MicroRunner::new(2);
    let mut cds = CooldownBook::new();
    runner.expressive_slot = Some(ActiveMicro {
        id: MicroId::TailGlance,
        elapsed_ms: 100,
        variant: 0,
    });
    let mctx = MicroContext {
        host: Behavior::Idle,
        host_elapsed_ms: 10_000,
        now: MonoMs(10_000),
        dt_ms: 5_000,
        policy: AmbientPolicy::Normal,
        personality: &c.personality,
        needs: &c.needs,
        age_months: 12.0,
        activity: 0.0,
        recent_pet_60s: false,
        near_window_ledge: false,
        affect: crate::affect::Affect::default(),
    };
    runner.tick(&mctx, &mut cds);
    assert_eq!(runner.expressive_slot.unwrap().elapsed_ms, 350);
}
