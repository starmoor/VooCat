//! 同伴传染性打哈欠与伸懒腰的确定性单元测试。

use crate::{
    affect::Affect,
    behavior::{ActionWeights, WanderFrequency, WindowPassMode},
    event::{Event, PeerAction, PeerCat},
    geom::{Point, Rect},
    perceive::{Perception, Presence, WindowInfo},
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, TerrainMap},
    time::MonoMs,
    world::World,
};

use super::*;

fn test_work() -> Rect {
    Rect::new(0, 0, 1920, 1040)
}

fn test_window(x: i32, y: i32) -> Rect {
    Rect::new(x, y, 192, 288)
}

fn make_peer(id: &str, head_x: i32, head_y: i32) -> PeerCat {
    PeerCat {
        id: id.to_string(),
        pos: Point::new(head_x - 96, head_y - 160),
        head: Point::new(head_x, head_y),
        facing_left: false,
        sleeping: false,
    }
}

fn make_ctx<'a>(
    perception: &'a Perception,
    terrain: &'a TerrainMap,
    window: Rect,
    peers: &'a [PeerCat],
    do_not_disturb: bool,
) -> Context<'a> {
    Context {
        perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window,
        work: test_work(),
        scale: 1.0,
        peers,
        terrain,
        support: Some(terrain.work_floor().id),
        window_terrain: true,
        do_not_disturb,
        dnd_span: None,
        jump_envelope: JumpEnvelope::default(),
        max_jump_hops: MAX_JUMP_HOPS,
        action_weights: ActionWeights::default(),
        use_fixed_action_weights: false,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: Affect::default(),
    }
}

fn active_perception() -> Perception {
    let mut p = Perception::default();
    p.presence = Presence::Active;
    p.input_available = true;
    p
}

#[test]
fn peer_within_600px_triggers_yawn_and_stretch_in_response_window() {
    for (action, expected) in [
        (PeerAction::Yawn, Behavior::Yawn),
        (PeerAction::Stretch, Behavior::Stretch),
    ] {
        let work = test_work();
        let win = test_window(400, 752);
        let mut terrain = TerrainMap::default();
        terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
        let perception = active_perception();
        let me = win.center();
        let peers = [make_peer("cat-b", me.x + 500, me.y)];
        let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x1122_3344);
        state.set_wander(WanderFrequency::Off);

        let t0 = MonoMs(10_000);
        state.note_peer_action("cat-b", action, t0);
        let ctx = make_ctx(&perception, &terrain, win, &peers, false);
        state.tick_contagion(MonoMs(t0.0 + 100), &ctx, AmbientPolicy::Normal);

        let (pending_action, fire_at) = state.contagion_pending().expect("600px 内应排期传染");
        assert_eq!(pending_action, action);
        assert!(
            fire_at.0 >= t0.0 + CONTAGION_WINDOW_MIN_MS
                && fire_at.0 <= t0.0 + CONTAGION_WINDOW_MAX_MS,
            "响应延迟应落在 2-5s：{fire_at:?}"
        );

        // 未到触发时刻前仍保持 Idle。
        state.tick_contagion(MonoMs(fire_at.0 - 1), &ctx, AmbientPolicy::Normal);
        assert_eq!(state.current, Behavior::Idle);

        // 到达触发时刻立即切入同款动作并进入冷却。
        state.tick_contagion(fire_at, &ctx, AmbientPolicy::Normal);
        assert_eq!(state.current, expected);
        assert!(state.contagion_in_cooldown(fire_at));
    }
}

#[test]
fn peer_beyond_600px_does_not_trigger_contagion() {
    let work = test_work();
    let win = test_window(200, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
    let perception = active_perception();
    let me = win.center();
    let peers = [make_peer("cat-far", me.x + 650, me.y)];
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x2233_4455);

    let t0 = MonoMs(10_000);
    state.note_peer_action("cat-far", PeerAction::Yawn, t0);
    let ctx = make_ctx(&perception, &terrain, win, &peers, false);
    for step in (0..=6_000).step_by(500) {
        state.tick_contagion(MonoMs(t0.0 + step), &ctx, AmbientPolicy::Normal);
        assert_eq!(state.contagion_pending(), None);
        assert_eq!(state.current, Behavior::Idle);
    }
}

#[test]
fn cooldown_prevents_infinite_ping_pong_chain() {
    let work = test_work();
    let win = test_window(400, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
    let perception = active_perception();
    let me = win.center();
    let peers = [make_peer("cat-b", me.x + 300, me.y)];
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x3344_5566);

    let t0 = MonoMs(10_000);
    state.note_peer_action("cat-b", PeerAction::Yawn, t0);
    let ctx = make_ctx(&perception, &terrain, win, &peers, false);
    state.tick_contagion(MonoMs(t0.0 + 100), &ctx, AmbientPolicy::Normal);
    let (_, fire_at) = state.contagion_pending().unwrap();
    state.tick_contagion(fire_at, &ctx, AmbientPolicy::Normal);
    assert_eq!(state.current, Behavior::Yawn);

    // 回到 Idle 后在冷却期内再次收到同伴动作，不应触发第二次传染。
    let t_retry = MonoMs(fire_at.0 + 20_000);
    state.enter_idle(t_retry);
    state.note_peer_action("cat-b", PeerAction::Stretch, t_retry);
    state.tick_contagion(MonoMs(t_retry.0 + 5_500), &ctx, AmbientPolicy::Normal);
    assert_eq!(state.current, Behavior::Idle);
    assert_eq!(state.contagion_pending(), None);

    // 超过冷却期后恢复正常传染。
    let t_after = MonoMs(fire_at.0 + CONTAGION_COOLDOWN_MS + 1_000);
    state.note_peer_action("cat-b", PeerAction::Stretch, t_after);
    state.tick_contagion(MonoMs(t_after.0 + 100), &ctx, AmbientPolicy::Normal);
    let (next_action, next_fire) = state.contagion_pending().expect("冷却结束后应恢复传染");
    assert_eq!(next_action, PeerAction::Stretch);
    state.tick_contagion(next_fire, &ctx, AmbientPolicy::Normal);
    assert_eq!(state.current, Behavior::Stretch);
}

#[test]
fn quiet_privacy_and_dnd_strictly_suppress_contagion() {
    let work = test_work();
    let win = test_window(400, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
    let me = win.center();
    let peers = [make_peer("cat-b", me.x + 250, me.y)];
    let t0 = MonoMs(10_000);

    // 1. 全屏 Quiet
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x4455_6677);
    let mut p = active_perception();
    p.windows.push(WindowInfo {
        id: 1,
        pid: 1,
        rect: work,
        app: String::new(),
        title: String::new(),
        minimized: false,
        fullscreen: true,
        category: crate::apps::Category::Work,
    });
    let ctx = make_ctx(&p, &terrain, win, &peers, false);
    state.note_peer_action("cat-b", PeerAction::Yawn, t0);
    state.tick_contagion(MonoMs(t0.0 + 5_500), &ctx, AmbientPolicy::Quiet);
    assert_eq!(state.contagion_pending(), None);
    assert_eq!(state.current, Behavior::Idle);

    // 2. 番茄钟免打扰 DND
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x4455_6677);
    let p = active_perception();
    let ctx = make_ctx(&p, &terrain, win, &peers, true);
    state.note_peer_action("cat-b", PeerAction::Stretch, t0);
    state.tick_contagion(MonoMs(t0.0 + 5_500), &ctx, AmbientPolicy::Normal);
    assert_eq!(state.contagion_pending(), None);
    assert_eq!(state.current, Behavior::Idle);

    // 3. 密码框隐私捂眼
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x4455_6677);
    let mut p = active_perception();
    p.password_focus = true;
    let ctx = make_ctx(&p, &terrain, win, &peers, false);
    state.note_peer_action("cat-b", PeerAction::Yawn, t0);
    state.tick_contagion(MonoMs(t0.0 + 5_500), &ctx, AmbientPolicy::Normal);
    assert_eq!(state.contagion_pending(), None);
    assert_eq!(state.current, Behavior::Idle);
}

#[test]
fn world_event_peer_action_and_own_export_roundtrip() {
    let work = test_work();
    let mut world = World::new(Point::new(400, 752), Point::new(192, 288), work, 0x7788);
    assert_eq!(world.own_peer_action(), None);
    world.handle(Event::Peers(vec![make_peer("cat-b", 600, 896)]));
    let t0 = MonoMs(5_000);
    world.handle(Event::PeerAction {
        id: "cat-b".into(),
        action: PeerAction::Yawn,
        now: t0,
    });
    let mut saw_yawn = false;
    for step in (100..=5_500).step_by(100) {
        world.handle(Event::Tick {
            now: MonoMs(t0.0 + step),
        });
        if world.own_peer_action() == Some(PeerAction::Yawn) {
            saw_yawn = true;
            break;
        }
    }
    assert!(saw_yawn, "World 应在 2–5s 窗内触发传染打哈欠并对外导出");
}

#[test]
fn sleeping_peer_within_range_does_not_trigger_contagion() {
    let work = test_work();
    let win = test_window(400, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
    let perception = active_perception();
    let me = win.center();
    let mut peer = make_peer("cat-sleep", me.x + 250, me.y);
    peer.sleeping = true;
    let peers = [peer];
    let t0 = MonoMs(10_000);

    for action in [PeerAction::Yawn, PeerAction::Stretch] {
        let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x5566_7788);
        state.note_peer_action("cat-sleep", action, t0);
        let ctx = make_ctx(&perception, &terrain, win, &peers, false);
        for step in (0..=6_000).step_by(500) {
            state.tick_contagion(MonoMs(t0.0 + step), &ctx, AmbientPolicy::Normal);
            assert_eq!(state.contagion_pending(), None);
            assert_eq!(state.current, Behavior::Idle);
        }
    }
}
