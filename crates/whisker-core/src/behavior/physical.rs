//! 行为层的物理强制态（被拎起 `Held`、松手下落 `Drop`）入口与捂眼或密码框聚焦期间物理步进。

use super::*;

const MAX_RELEASE_VY: f32 = 650.0;
const DROP_SNAP_PX: f32 = 4.0;

impl BehaviorState {
    /// 左键拎起：清空当前计划与待办并立刻进入 `Held`（`started` 取最近已知 `MonoMs`）。
    pub fn start_drag(&mut self, now: Option<MonoMs>) {
        if self.current == Behavior::Held {
            return;
        }
        self.runner.clear_queue();
        self.runner.active = ActiveAction {
            behavior: Behavior::Held,
            started: now,
            deadline: None,
            phase: 0.0,
            on_fail: StepFail::Abort,
            payload: ActionPayload::Held { struggled: false },
        };
        self.current = Behavior::Held;
        self.micros.sync_host(Behavior::Held);
        self.pending_flavor = None;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.wander_idle_ms = 0;
    }

    /// 左键松手：从 `Held` 进入 `Drop`。若已在地面线 `round(4*scale)` 内则立刻吸附并开始 180ms 压扁缓冲。
    pub fn end_drag(
        &mut self,
        now: Option<MonoMs>,
        win_vel_y_logical: f32,
        window: Rect,
        work: Rect,
        scale: f32,
    ) -> Option<(Point, LandingEvent)> {
        let ActionPayload::Held { struggled } = self.runner.active.payload else {
            return None;
        };
        let s = safe_scale(scale);
        let floor = floor_y(&work, &window);
        let raw_vy = if win_vel_y_logical.is_finite() {
            win_vel_y_logical * s
        } else {
            0.0
        };
        let vy = raw_vy.clamp(0.0, MAX_RELEASE_VY * s);
        let snap_dist = (DROP_SNAP_PX * s).round() as i32;
        if floor.saturating_sub(window.y) <= snap_dist {
            let impact = (vy / (580.0 * s)).clamp(0.45, 1.0);
            let drop_height_logical = floor.saturating_sub(window.y).max(0) as f32 / s;
            self.runner.active = ActiveAction {
                behavior: Behavior::Drop,
                started: now,
                deadline: None,
                phase: 0.0,
                on_fail: StepFail::Abort,
                payload: ActionPayload::Drop {
                    vx: 0.0,
                    vy: 0.0,
                    start_y: window.y,
                    from_struggle: struggled,
                    landing_ms: Some(0),
                    impact,
                },
            };
            self.current = Behavior::Drop;
            self.micros.sync_host(Behavior::Drop);
            Some((
                Point::new(window.x, floor),
                LandingEvent {
                    impact,
                    drop_height_logical,
                    from_struggle: struggled,
                },
            ))
        } else {
            self.runner.active = ActiveAction {
                behavior: Behavior::Drop,
                started: now,
                deadline: None,
                phase: 0.0,
                on_fail: StepFail::Abort,
                payload: ActionPayload::Drop {
                    vx: 0.0,
                    vy,
                    start_y: window.y,
                    from_struggle: struggled,
                    landing_ms: None,
                    impact: 0.0,
                },
            };
            self.current = Behavior::Drop;
            self.micros.sync_host(Behavior::Drop);
            None
        }
    }

    /// 退出物理强制态（用于开箱启动或读档恢复）。
    pub fn cancel_physical(&mut self, now: MonoMs) {
        self.micros.clear();
        self.pending_flavor = None;
        if self.current.is_physical() {
            self.runner.clear_queue();
            self.enter_idle(now);
        }
    }

    /// 布局切换或瞬移时清零下落速度，避免跨屏产生虚假惯性。
    pub fn zero_drop_velocity(&mut self) {
        if let ActionPayload::Drop { vx, vy, .. } = &mut self.runner.active.payload {
            *vx = 0.0;
            *vy = 0.0;
        }
    }

    /// 捂眼或密码框聚焦期间仍推进 `Held`/`Drop` 的物理步进，跳过微动作、待办、抢占与自主调度。
    pub fn tick_physical(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> TickOutput {
        self.micros.clear();
        if !self.current.is_physical() {
            return TickOutput::default();
        }
        self.runner.active.ensure_started(now);
        let dt_clamped = dt_ms.min(250);
        let policy = self.ambient_policy(ctx);
        let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, false);
        if matches!(outcome, StepOutcome::Done | StepOutcome::Failed) {
            self.runner.plan.clear();
            self.enter_idle(now);
        }
        out
    }
}
