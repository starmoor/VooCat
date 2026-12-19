//! 拎起清理待办、静默模式兴趣抑制与微动作单拍 `dt_ms` 钳制测试。

use super::super::{
    super::state::{ActionPayload as Payload, PlanStep, StepFail},
    *,
};

#[test]
fn start_drag_clears_pending_quiet_blocks_interest_and_micro_clamps_dt() {
    use crate::{apps::Category, perceive::WindowInfo};

    let mut b = BehaviorState::new(Point::new(400, 752), 17);
    b.runner.pending = Some(super::super::super::ActionRequest::new(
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
        action_weights: super::super::super::ActionWeights::DEV_FIXED,
        use_fixed_action_weights: super::super::super::USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: super::super::super::WindowPassMode::Block,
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
