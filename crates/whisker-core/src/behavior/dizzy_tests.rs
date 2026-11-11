//! 晕眩状态机与近距光标绕头转圈检测单元测试。

use std::f32::consts::TAU;

use crate::{
    apps::Category,
    behavior::{
        ActionPayload, ActionWeights, Behavior, BehaviorState, Context, DIZZY_DEFAULT_MS, PlanStep,
        StepFail, WalkPurpose, WindowPassMode, sample_preview_dizzy,
    },
    event::Event,
    geom::{Point, Rect},
    mind::FlavorReason,
    perceive::{MouseKind, Perception, WindowInfo},
    pose::{CAT_TOP, HEAD_CENTER, Pose},
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, TerrainMap},
    time::{MonoMs, UnixMs},
    world::World,
};

struct Harness {
    state: BehaviorState,
    perception: Perception,
    terrain: TerrainMap,
    window: Rect,
    work: Rect,
    scale: f32,
    now: u64,
}

fn make_ctx<'a>(
    perception: &'a Perception,
    terrain: &'a TerrainMap,
    window: Rect,
    work: Rect,
    scale: f32,
) -> Context<'a> {
    Context {
        perception,
        needs: Needs::default(),
        personality: Personality::from_seed(42),
        age_months: 12.0,
        window,
        work,
        scale,
        peers: &[],
        terrain,
        support: Some(terrain.work_floor().id),
        window_terrain: false,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: JumpEnvelope::default(),
        max_jump_hops: 1,
        action_weights: ActionWeights::default(),
        use_fixed_action_weights: true,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    }
}

impl Harness {
    fn new(scale: f32) -> Self {
        let work = Rect::new(0, 0, 1920, 1040);
        let w = (192.0 * scale).round() as i32;
        let h = (288.0 * scale).round() as i32;
        let window = Rect::new(500, 1040 - h, w, h);
        let terrain = TerrainMap::new(0, work, window, scale);
        Self {
            state: BehaviorState::new(Point::new(window.x, window.y), 42),
            perception: Perception::new(),
            terrain,
            window,
            work,
            scale,
            now: 1000,
        }
    }

    fn head(&self) -> Point {
        let ctx = make_ctx(
            &self.perception,
            &self.terrain,
            self.window,
            self.work,
            self.scale,
        );
        self.state.head_center(MonoMs(self.now), &ctx)
    }

    fn enter(&mut self, step: PlanStep) {
        let ctx = make_ctx(
            &self.perception,
            &self.terrain,
            self.window,
            self.work,
            self.scale,
        );
        self.state.enter_step(step, MonoMs(self.now), &ctx);
    }

    fn step_cursor(&mut self, cursor: Option<Point>, dt_ms: u64) {
        self.now += dt_ms;
        self.perception.cursor = cursor;
        self.state.set_live_cursor(None);
        let ctx = make_ctx(
            &self.perception,
            &self.terrain,
            self.window,
            self.work,
            self.scale,
        );
        let _ = self.state.tick(MonoMs(self.now), dt_ms, &ctx);
    }

    fn orbit(&mut self, turns: f32, steps: usize, radius_logical: f32, dt_ms: u64, dir: f32) {
        let anchor = self.head();
        let r = radius_logical * self.scale;
        for i in 0..=steps {
            let theta = dir * turns * TAU * (i as f32 / steps as f32);
            let pt = Point::new(
                anchor.x + (theta.cos() * r).round() as i32,
                anchor.y + (theta.sin() * r).round() as i32,
            );
            self.step_cursor(Some(pt), dt_ms);
        }
    }
}

#[test]
fn orbit_cw_and_ccw_trigger_dizzy_and_cue() {
    for dir in [1.0f32, -1.0] {
        let mut h = Harness::new(1.0);
        h.orbit(1.0, 20, 64.0, 33, dir);
        assert!(!h.state.is_dizzy(), "dir={dir}: 仅转一圈不应误触发");

        h.orbit(2.4, 52, 64.0, 33, dir);
        assert!(h.state.is_dizzy(), "dir={dir}: 连续绕头约两圈应触发晕眩");
        assert_eq!(h.state.current, Behavior::Idle);
        let cue = h
            .state
            .take_flavor_cue()
            .expect("触发晕眩应挂出 FlavorReason::Dizzy");
        assert_eq!(cue.reason, FlavorReason::Dizzy);
        let pose = h.state.pose(MonoMs(h.now), &Pose::default());
        assert!(pose.dizzy > 0.0);
        assert!(pose.dizzy_phase * dir >= 0.0);
    }
}

#[test]
fn oscillation_does_not_trigger_dizzy() {
    let mut h = Harness::new(1.0);
    let anchor = h.head();
    for i in 0..180 {
        let theta = (i as f32 * 0.25).sin() * 1.6;
        let pt = Point::new(
            anchor.x + (theta.cos() * 70.0).round() as i32,
            anchor.y + (theta.sin() * 70.0).round() as i32,
        );
        h.step_cursor(Some(pt), 33);
    }
    assert!(!h.state.is_dizzy(), "来回摆动正负抵消不应触发晕眩");
}

#[test]
fn far_and_inner_deadzone_cursors_do_not_trigger() {
    for radius in [6.0f32, 240.0] {
        let mut h = Harness::new(1.0);
        h.orbit(4.0, 90, radius, 33, 1.0);
        assert!(!h.state.is_dizzy(), "radius={radius} 不应触发晕眩");
    }
}

#[test]
fn decay_over_pause_prevents_trigger() {
    let mut h = Harness::new(1.0);
    for _ in 0..3 {
        h.orbit(1.2, 28, 64.0, 33, 1.0);
        assert!(!h.state.is_dizzy());
        let anchor = h.head();
        let hold = Point::new(anchor.x + 64, anchor.y);
        for _ in 0..45 {
            h.step_cursor(Some(hold), 33);
        }
    }
    assert!(!h.state.is_dizzy(), "分段停顿后应自然衰减，不应跨秒攒满");
}

#[test]
fn cooldown_blocks_immediate_retrigger_and_recovers() {
    let mut h = Harness::new(1.0);
    h.orbit(2.5, 56, 64.0, 33, 1.0);
    assert!(h.state.is_dizzy());
    // 推进 3 秒等晕眩结束（仍在 12 秒冷却内）。
    for _ in 0..20 {
        h.step_cursor(None, 200);
    }
    assert!(!h.state.is_dizzy());
    h.orbit(3.0, 64, 64.0, 33, 1.0);
    assert!(!h.state.is_dizzy(), "冷却期内不应立刻再次触发");

    // 越过冷却期后可再次触发。
    for _ in 0..70 {
        h.step_cursor(None, 200);
    }
    h.orbit(2.5, 56, 64.0, 33, -1.0);
    assert!(h.state.is_dizzy(), "冷却结束后应可再次触发");
}

#[test]
fn quiet_sleep_and_physical_states_do_not_trigger() {
    // 全屏 Quiet
    let mut quiet = Harness::new(1.0);
    quiet.perception.windows.push(WindowInfo {
        id: 1,
        pid: 1,
        rect: quiet.work,
        fullscreen: true,
        minimized: false,
        title: String::new(),
        app: String::new(),
        category: Category::Other,
    });
    quiet.orbit(3.5, 80, 64.0, 33, 1.0);
    assert!(!quiet.state.is_dizzy(), "全屏 Quiet 不应触发");

    // 睡眠 Sleep
    let mut asleep = Harness::new(1.0);
    asleep.enter(PlanStep::new(
        Behavior::Sleep,
        ActionPayload::None,
        StepFail::Abort,
    ));
    asleep.orbit(3.5, 80, 64.0, 33, 1.0);
    assert!(!asleep.state.is_dizzy(), "睡眠态不应触发");

    // 被拎起 Held
    let mut held = Harness::new(1.0);
    held.state.start_drag(Some(MonoMs(held.now)));
    held.orbit(3.5, 80, 64.0, 33, 1.0);
    assert!(!held.state.is_dizzy(), "拖拽物理态不应由绕圈触发");

    // 输入不可用
    let mut no_in = Harness::new(1.0);
    no_in.perception.input_available = false;
    no_in.orbit(3.5, 80, 64.0, 33, 1.0);
    assert!(!no_in.state.is_dizzy(), "无输入权限时不应触发");
}

#[test]
fn scale_scales_orbit_radius_and_interrupts_wander() {
    let mut h = Harness::new(2.0);
    let target = Point::new(h.window.x + 260, h.window.y);
    h.enter(PlanStep::new(
        Behavior::Walk,
        ActionPayload::walk(target, WalkPurpose::Wander),
        StepFail::Abort,
    ));
    // 2x DPI 下 120 逻辑 px 对应 240 物理 px，仍在 180 逻辑 px 阈值内。
    h.orbit(2.6, 56, 120.0, 33, 1.0);
    assert!(h.state.is_dizzy(), "2x DPI 下按逻辑半径换算应正常触发");
    assert_eq!(h.state.current, Behavior::Idle, "触发后应平稳停回 Idle");
}

#[test]
fn shared_trigger_hook_and_world_privacy_clear() {
    let work = Rect::new(0, 0, 1920, 1040);
    let pos = Point::new(500, 1040 - 288);
    let size = Point::new(192, 288);
    let mut w = World::new(pos, size, work, 7);
    let head = Point::new(
        pos.x + HEAD_CENTER.0 as i32,
        pos.y + (CAT_TOP + HEAD_CENTER.1) as i32,
    );
    let mut mono = 1000u64;
    // 用 Event::Cursor（不发 Event::Mouse）验证 World 轮询光标同样能触发。
    for i in 0..=64 {
        let theta = 2.6 * TAU * (i as f32 / 64.0);
        let c = Point::new(
            head.x + (theta.cos() * 68.0).round() as i32,
            head.y + (theta.sin() * 68.0).round() as i32,
        );
        mono += 33;
        w.handle(Event::Cursor {
            pos: c,
            on_body: false,
        });
        w.handle(Event::Tick { now: MonoMs(mono) });
    }
    assert!(w.pose(MonoMs(mono)).dizzy > 0.0, "World 轮询光标应触发晕眩");

    // 密码框聚焦后立即清除晕眩。
    mono += 16;
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(mono),
    });
    assert_eq!(w.pose(MonoMs(mono)).dizzy, 0.0, "隐私捂眼应清除晕眩");

    // 捂眼期间绕圈不触发。
    for i in 0..=64 {
        let theta = 3.0 * TAU * (i as f32 / 64.0);
        let c = Point::new(
            head.x + (theta.cos() * 68.0).round() as i32,
            head.y + (theta.sin() * 68.0).round() as i32,
        );
        mono += 33;
        w.handle(Event::Mouse {
            pos: c,
            kind: MouseKind::Move,
            now: MonoMs(mono),
        });
        w.handle(Event::Observe {
            now: UnixMs(1_700_000_000_000 + mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
    }
    assert_eq!(w.pose(MonoMs(mono)).dizzy, 0.0, "隐私捂眼期间不应触发晕眩");

    // 独立共享入口供剧烈甩动反应在非睡眠态直接调用。
    let mut h = Harness::new(1.0);
    h.state.start_drag(Some(MonoMs(h.now)));
    h.state.trigger_dizzy(MonoMs(h.now), DIZZY_DEFAULT_MS, -1.0);
    assert!(h.state.is_dizzy());
    h.step_cursor(None, 250);
    let pose = h.state.pose(MonoMs(h.now), &Pose::default());
    assert!(pose.dizzy > 0.5);
    assert_eq!(h.state.current, Behavior::Held, "被拎起时不应强退 Held");

    // 预览采样在峰值段返回有限且非零的晕眩强度。
    let preview = sample_preview_dizzy(0.95);
    assert!(preview.dizzy > 0.99 && preview.dizzy_phase.is_finite());
}

#[test]
fn dizzy_handles_extreme_coords_and_zero_duration_safely() {
    let mut h = Harness::new(1.0);
    h.step_cursor(Some(Point::new(i32::MAX, i32::MIN)), 33);
    h.step_cursor(Some(Point::new(i32::MIN, i32::MAX)), 33);
    assert!(!h.state.is_dizzy());

    h.state.trigger_dizzy(MonoMs(h.now), 0, f32::NAN);
    assert!(h.state.is_dizzy());
    h.step_cursor(None, 100);
    let pose = h.state.pose(MonoMs(h.now), &Pose::default());
    assert!(pose.dizzy.is_finite() && pose.dizzy_phase.is_finite());
    assert!(h.state.frame_rate_tier() == crate::behavior::FrameRateTier::Full60);
    assert!(h.state.has_heading());

    // duration_ms 接近或等于 u64::MAX 时不应在内层加法溢出，且冷却水位饱和至 u64::MAX。
    for dur in [u64::MAX, u64::MAX - 1] {
        let mut big = Harness::new(1.0);
        big.state.trigger_dizzy(MonoMs(big.now), dur, 1.0);
        assert!(big.state.is_dizzy());
        big.step_cursor(None, 250);
        let p = big.state.pose(MonoMs(big.now), &Pose::default());
        assert!(p.dizzy.is_finite() && p.dizzy_phase.is_finite());
        big.state.clear_dizzy();
        big.orbit(3.0, 64, 64.0, 33, 1.0);
        assert!(
            !big.state.is_dizzy(),
            "dur={dur} 饱和冷却期内不应立刻复触发"
        );
    }

    // 显式触发与 enter.rs 清理口径对称：Sleep / Jump / Peek 下直接忽略。
    for blocked in [Behavior::Sleep, Behavior::Jump, Behavior::Peek] {
        let mut b = Harness::new(1.0);
        b.state.current = blocked;
        b.state.trigger_dizzy(MonoMs(b.now), DIZZY_DEFAULT_MS, 1.0);
        assert!(!b.state.is_dizzy(), "{blocked:?} 不应允许显式触发晕眩");
        assert!(b.state.take_flavor_cue().is_none());
    }
}

#[test]
fn violent_drag_shake_triggers_dizzy_and_world_fear_impulse() {
    let mut h = Harness::new(1.0);
    h.state.start_drag(Some(MonoMs(h.now)));
    // 温和拖动不累计甩动能量也不触发晕眩。
    for _ in 0..40 {
        h.now += 16;
        assert!(!h.state.step_drag_shake(MonoMs(h.now), 16, [180.0, 40.0]));
    }
    assert_eq!(h.state.drag_shake_intensity(), 0.0);
    assert!(!h.state.is_dizzy());

    // 非有限加速度安全衰减不崩溃。
    h.now += 16;
    assert!(
        !h.state
            .step_drag_shake(MonoMs(h.now), 16, [f32::NAN, f32::INFINITY])
    );

    // 剧烈左右甩动：先抬升甩动强度（炸毛/飞机耳），持续后触发共享晕眩。
    let mut saw_mid_shake = false;
    let mut triggered = false;
    for i in 0..90 {
        h.now += 16;
        let dir = if i % 4 < 2 { 1.0 } else { -1.0 };
        if h.state
            .step_drag_shake(MonoMs(h.now), 16, [dir * 960.0, 0.0])
        {
            triggered = true;
            break;
        }
        if h.state.drag_shake_intensity() > 0.2 {
            let p = h.state.pose(MonoMs(h.now), &Pose::default());
            assert!(p.fur_puff > 0.1, "剧烈甩动途中应伴随短暂炸毛");
            saw_mid_shake = true;
        }
    }
    assert!(saw_mid_shake, "触发前应观测到中间甩动强度");
    assert!(
        triggered && h.state.is_dizzy(),
        "持续剧烈甩动应触发共享晕眩"
    );
    assert_eq!(h.state.current, Behavior::Held, "触发晕眩不应强退 Held");

    // 端到端 World：DragStart + 真实频率（~3.9 Hz）来回剧烈拖拽触发晕眩并叠加恐惧情绪脉冲。
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(600, 500), Point::new(192, 288), work, 9);
    let mut mono = 2000u64;
    w.handle(Event::Tick { now: MonoMs(mono) });
    w.handle(Event::DragStart {
        pos: Point::new(696, 620),
    });
    let fear_after_grab = w.affect().fear;
    for i in 0..160 {
        let dx = if i % 16 < 8 { 28 } else { -28 };
        w.handle(Event::DragDelta { dx, dy: 0 });
        mono += 16;
        w.handle(Event::Tick { now: MonoMs(mono) });
        if w.pose(MonoMs(mono)).dizzy > 0.0 {
            break;
        }
    }
    assert!(w.pose(MonoMs(mono)).dizzy > 0.0, "World 剧烈甩动应触发晕眩");
    assert!(
        w.affect().fear > fear_after_grab,
        "剧烈甩动触发晕眩应叠加恐惧情绪脉冲"
    );
}
