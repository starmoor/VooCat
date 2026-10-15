//! 窗边垂腿/探爪微动作（`MicroId::LedgeDangle`）门控、边距换算与姿态有限性测试。

use crate::{
    apps::Category,
    geom::{Point, Rect, floor_y},
    perceive::{Perception, WindowInfo},
    pose::Pose,
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, SurfaceId, TerrainMap, foot_to_win, scale_px},
    time::MonoMs,
};

use super::{
    ActionWeights, Behavior, Context, WindowPassMode,
    enter::{LEDGE_MICRO_MARGIN_PX, is_near_window_ledge},
    micro::{ActiveMicro, MicroContext, MicroId, MicroRunner},
    micro_poses::apply_micro,
    spec::AmbientPolicy,
    state::CooldownBook,
};

fn count_ledge_fires(near_window_ledge: bool, total_ms: u64) -> u32 {
    let mut runner = MicroRunner::new(7);
    let mut cds = CooldownBook::new();
    let p = Personality::default();
    let n = Needs::default();
    let mut fires = 0;
    let mut now = 0;
    while now < total_ms {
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
            near_window_ledge,
        };
        let tick = runner.tick(&ctx, &mut cds);
        if tick.triggered_detail == Some(MicroId::LedgeDangle) {
            fires += 1;
        }
    }
    fires
}

#[test]
fn ledge_dangle_only_fires_when_near_window_ledge() {
    assert_eq!(count_ledge_fires(false, 60_000), 0);
    assert!(count_ledge_fires(true, 60_000) >= 3);
}

#[test]
fn ledge_dangle_clears_immediately_when_leaving_ledge() {
    let mut runner = MicroRunner::new(1);
    let mut cds = CooldownBook::new();
    let p = Personality::default();
    let n = Needs::default();
    runner.detail_slot = Some(ActiveMicro {
        id: MicroId::LedgeDangle,
        elapsed_ms: 100,
        variant: 0,
    });
    let ctx = MicroContext {
        host: Behavior::Idle,
        host_elapsed_ms: 5_000,
        now: MonoMs(5_000),
        dt_ms: 16,
        policy: AmbientPolicy::Normal,
        personality: &p,
        needs: &n,

        age_months: 12.0,
        activity: 0.0,
        recent_pet_60s: false,
        near_window_ledge: false,
    };
    runner.tick(&ctx, &mut cds);
    assert!(runner.detail_slot.is_none());
}

fn make_ctx<'a>(
    perception: &'a Perception,
    terrain: &'a TerrainMap,
    work: Rect,
    window: Rect,
    scale: f32,
    support: Option<SurfaceId>,
) -> Context<'a> {
    Context {
        perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window,
        work,
        scale,
        peers: &[],
        terrain,
        support,
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: JumpEnvelope::DEV_FIXED,
        max_jump_hops: MAX_JUMP_HOPS,
        action_weights: ActionWeights::DEV_FIXED,
        use_fixed_action_weights: true,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
    }
}

#[test]
fn is_near_window_ledge_checks_work_floor_and_scaled_margin() {
    let scale = 1.5f32;
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Rect::new(0, 0, (192.0 * scale) as i32, (288.0 * scale) as i32);
    let win = WindowInfo {
        id: 1,
        pid: 10,
        rect: Rect::new(300, 600, 600, 300),
        title: "Editor".into(),
        app: "editor.exe".into(),
        category: Category::Work,
        minimized: false,
        fullscreen: false,
    };
    let mut terrain = TerrainMap::new(0, work, size, scale);
    terrain.rebuild(0, work, size, scale, &[win], MonoMs(100));
    let plat = terrain
        .platforms()
        .iter()
        .copied()
        .find(|p| p.id == SurfaceId::WindowTop { id: 1, pid: 10 })
        .unwrap();
    let perception = Perception::default();
    let margin = scale_px(LEDGE_MICRO_MARGIN_PX, scale);

    // 地面上即使贴近安全边也不触发。
    let fy = floor_y(&work, &size);
    let floor_win = Rect::new(size.w / 2, fy, size.w, size.h);
    let wf_ctx = make_ctx(
        &perception,
        &terrain,
        work,
        floor_win,
        scale,
        Some(terrain.work_floor().id),
    );
    assert!(!is_near_window_ledge(&wf_ctx, true));
    assert!(!is_near_window_ledge(&wf_ctx, false));

    // 窗顶距左安全边正好等于 16px * scale：面左命中，背对（面右）不命中。
    let at_edge_pos = foot_to_win(Point::new(plat.safe_l + margin, plat.y), &size, scale);
    let at_edge = Rect::new(at_edge_pos.x, at_edge_pos.y, size.w, size.h);
    let left_ctx = make_ctx(&perception, &terrain, work, at_edge, scale, Some(plat.id));
    assert!(is_near_window_ledge(&left_ctx, true));
    assert!(!is_near_window_ledge(&left_ctx, false));

    // 窗顶距右安全边正好等于 16px * scale：面右命中，背对（面左）不命中。
    let at_right_pos = foot_to_win(Point::new(plat.safe_r - margin, plat.y), &size, scale);
    let at_right = Rect::new(at_right_pos.x, at_right_pos.y, size.w, size.h);
    let right_ctx = make_ctx(&perception, &terrain, work, at_right, scale, Some(plat.id));
    assert!(is_near_window_ledge(&right_ctx, false));
    assert!(!is_near_window_ledge(&right_ctx, true));

    // 窗顶居中（超过 16px * scale）-> 不命中。
    let mid_pos = foot_to_win(
        Point::new((plat.safe_l + plat.safe_r) / 2, plat.y),
        &size,
        scale,
    );
    let mid = Rect::new(mid_pos.x, mid_pos.y, size.w, size.h);
    let mid_ctx = make_ctx(&perception, &terrain, work, mid, scale, Some(plat.id));
    assert!(!is_near_window_ledge(&mid_ctx, true));
    assert!(!is_near_window_ledge(&mid_ctx, false));
}

#[test]
fn ledge_dangle_poses_modify_pose_and_stay_finite() {
    for variant in 0..3 {
        let base = Pose::default();
        let mut pose = base;
        apply_micro(
            ActiveMicro {
                id: MicroId::LedgeDangle,
                elapsed_ms: 500,
                variant,
            },
            &mut pose,
        );
        assert_ne!(pose, base, "variant {variant} 应产生可见姿态偏移");
        assert!(pose.head_tilt.is_finite() && pose.body_tilt.is_finite());
        assert!(pose.leg_dx[0].is_finite() && pose.tail_wag.is_finite());
        assert_eq!(pose.gaze_y, base.gaze_y, "视线应统一走 gaze_override");
    }
    let mut runner = MicroRunner::new(1);
    runner.detail_slot = Some(ActiveMicro {
        id: MicroId::LedgeDangle,
        elapsed_ms: 500,
        variant: 1,
    });
    assert!(matches!(
        runner.gaze_override(false, 0.0),
        Some(crate::gaze::GazeOverride::Fixed(_, y)) if y > 0.5
    ));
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
