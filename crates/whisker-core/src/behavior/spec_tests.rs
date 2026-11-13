//! 行为层 R9b 契约规格、计划队列、待办过期与全屏安静模式的单元测试。

use super::*;
use crate::{
    apps::Category,
    behavior::state::{
        ActionPayload, ActionPlan, MAX_PLAN_STEPS, PENDING_REQUEST_TTL_MS, PlanStep, StepFail,
    },
    perceive::{Presence, WindowInfo},
};
use crate::{
    perceive::Perception,
    stats::{Needs, Personality},
    terrain::JumpEnvelope,
};

static PLAN_TERRAIN: std::sync::LazyLock<crate::terrain::TerrainMap> =
    std::sync::LazyLock::new(|| {
        crate::terrain::TerrainMap::new(
            0,
            Rect::new(0, 0, 1920, 1040),
            Rect::new(0, 0, 192, 288),
            1.0,
        )
    });

fn ctx<'a>(perception: &'a Perception, window: Rect) -> Context<'a> {
    Context {
        perception,
        needs: Needs {
            hunger: 30.0,
            thirst: 25.0,
            fatigue: 20.0,
            weight: 30.0,
            happiness: 70.0,
            ..Needs::default()
        },
        personality: Personality::default(),
        age_months: 12.0,
        window,
        work: Rect::new(0, 0, 1920, 1040),
        scale: 1.0,
        peers: &[],
        terrain: &PLAN_TERRAIN,
        support: None,
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: JumpEnvelope::DEV_FIXED,
        max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
        action_weights: ActionWeights::DEV_FIXED,
        use_fixed_action_weights: USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    }
}

#[test]
fn action_plan_enforces_four_step_cap_without_overwriting() {
    let mut plan = ActionPlan::new();
    for _ in 0..MAX_PLAN_STEPS {
        assert!(plan.push(PlanStep::new(
            Behavior::Idle,
            ActionPayload::None,
            StepFail::Abort
        )));
    }
    assert_eq!(plan.len(), MAX_PLAN_STEPS);
    assert!(!plan.push(PlanStep::new(
        Behavior::Sleep,
        ActionPayload::None,
        StepFail::Abort
    )));
    assert_eq!(plan.last_behavior(), Some(Behavior::Idle));
    assert!(plan.pop().is_some());
    assert!(plan.push(PlanStep::new(
        Behavior::Stretch,
        ActionPayload::None,
        StepFail::Abort
    )));
    assert_eq!(plan.last_behavior(), Some(Behavior::Stretch));
}

#[test]
fn pending_request_waits_for_pounce_and_respects_ttl() {
    let perception = Perception::new();
    let c = ctx(&perception, Rect::new(500, 752, 192, 288));
    let mut b = BehaviorState::new(Point::new(500, 752), 5);
    // Pounce 为 PhysicalOnly，期间外部 Stretch 进入单槽待办。
    b.perform(Behavior::Pounce, MonoMs(100), &c);
    assert_eq!(b.current, Behavior::Pounce);
    b.perform(Behavior::Stretch, MonoMs(200), &c);
    assert_eq!(b.current, Behavior::Pounce);
    // 800ms 后 Pounce 结束（1000ms），待办在 2000ms TTL 内应被消费。
    b.tick(MonoMs(1000), 100, &c);
    b.tick(MonoMs(1100), 100, &c);
    assert_eq!(b.current, Behavior::Stretch);

    // 超过 TTL 的待办应被自动丢弃。
    let mut b2 = BehaviorState::new(Point::new(500, 752), 5);
    b2.perform(Behavior::Pounce, MonoMs(0), &c);
    b2.perform(Behavior::Stretch, MonoMs(10), &c);
    b2.tick(MonoMs(10 + PENDING_REQUEST_TTL_MS + 1), 100, &c);
    assert_ne!(b2.current, Behavior::Stretch);
}

#[test]
fn inv_a9_fullscreen_quiet_suppresses_disruptive_actions() {
    let mut perception = Perception::new();
    perception.presence = Presence::Active;
    perception.input_available = true;
    perception.activity = 0.9;
    perception.cursor = Some(Point::new(620, 820));
    perception.cursor_speed = 900.0;
    perception.snapshot_windows(vec![WindowInfo {
        id: 1,
        pid: 1,
        rect: Rect::new(0, 0, 1920, 1080),
        title: "Game".into(),
        app: "game.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: true,
    }]);
    let mut b = BehaviorState::new(Point::new(500, 752), 9);
    b.set_wander(WanderFrequency::Normal);
    b.awake_budget_ms = 60 * 60_000;
    b.interest = 1.0;
    b.near_cursor_ms = INTERACT_DWELL_MS;
    let c = ctx(&perception, Rect::new(500, 752, 192, 288));
    for i in 1..=300u64 {
        b.tick(MonoMs(i * 100), 100, &c);
        assert!(
            !matches!(
                b.current,
                Behavior::Walk
                    | Behavior::Watch
                    | Behavior::ChaseCursor
                    | Behavior::Type
                    | Behavior::Greet
            ),
            "全屏安静模式不应触发 {:?}",
            b.current
        );
    }
}
