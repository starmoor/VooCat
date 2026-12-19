//! 行为层的物理强制态（被拎起 `Held`、下落 `Drop`、跳跃 `Jump`）入口、支撑辅助与捂眼期间物理步进。
//! 子模块导航：拎起与下落入口 `drag_drop`；扑跃物理步进 `pounce`。

mod drag_drop;
mod pounce;
#[cfg(test)]
pub(super) use pounce::POUNCE_HIT_RADIUS;

use super::{state::PouncePhase, *};

impl BehaviorState {
    /// 退出物理强制态（用于开箱启动或读档恢复）。
    pub fn cancel_physical(&mut self, now: MonoMs) {
        self.window_pass = None;
        self.clear_micros();
        if self.current.is_physical() {
            self.runner.clear_queue();
            self.enter_idle(now);
        }
    }

    /// 当前动作是否依赖脚下支撑面（`Jump` 仅蓄力/落地依赖，`Drop` 仅落地缓冲依赖）。
    pub fn requires_support(&self) -> bool {
        self.runner.active.requires_support()
    }

    /// 当前是否处于 `Pounce` 腾空扑击段（供世界层触发起跳音效）。
    pub fn is_pounce_in_flight(&self) -> bool {
        matches!(
            self.runner.active.payload,
            ActionPayload::Pounce(p) if p.phase == PouncePhase::Flight
        )
    }

    /// 当前是否处于离地滞空状态（被拎起、自由坠落、跳跃飞行、扑跃腾空）；期间不得渲染地面接触影。
    pub fn is_airborne(&self) -> bool {
        self.is_held()
            || matches!(
                self.runner.active.payload,
                ActionPayload::Drop {
                    landing_ms: None,
                    ..
                }
            )
            || self.is_jump_in_flight()
            || self.is_pounce_in_flight()
    }

    /// 当前是否正在播放打喷嚏微动作（供世界层触发 `SoundCue::Sneeze`）。
    pub fn is_sneezing(&self) -> bool {
        self.micros
            .expressive_slot
            .is_some_and(|m| m.id == MicroId::Sneeze)
    }

    /// 当前主动作相位（弧度），用于打字敲击等周期音效采样。
    pub fn active_phase(&self) -> f32 {
        self.runner.active.phase
    }

    /// 随窗平移时同步偏移 `Walk` 目标点并夹回当前平台安全带。
    pub fn shift_walk_target(&mut self, dx: i32, min_win_x: i32, max_win_x: i32, win_y: i32) {
        if let ActionPayload::Walk { target, .. } = &mut self.runner.active.payload {
            let hi = max_win_x.max(min_win_x);
            target.x = target.x.saturating_add(dx).clamp(min_win_x, hi);
            target.y = win_y;
        }
    }

    /// 布局切换或瞬移时清零下落速度，避免跨屏产生虚假惯性。
    pub fn zero_drop_velocity(&mut self) {
        if let ActionPayload::Drop { vx, vy, .. } = &mut self.runner.active.payload {
            *vx = 0.0;
            *vy = 0.0;
        }
    }

    /// 捂眼或密码框聚焦期间仍推进 `Held`/`Drop`/`Jump` 的物理步进，跳过微动作、待办、抢占与自主调度。
    pub fn tick_physical(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> TickOutput {
        self.micros.clear();
        self.dizzy.clear();
        if !self.current.is_physical() {
            return TickOutput::default();
        }
        self.runner.active.ensure_started(now);
        let dt_clamped = dt_ms.min(250);
        let policy = self.ambient_policy(ctx);
        let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, false);
        match outcome {
            StepOutcome::Transition(step) => self.enter_step(step, now, ctx),
            StepOutcome::Done | StepOutcome::Failed => {
                self.runner.plan.clear();
                self.enter_idle(now);
            }
            StepOutcome::Continue => {}
        }
        out
    }
}

#[cfg(test)]
impl BehaviorState {
    pub(crate) fn set_drop_velocity_for_test(&mut self, new_vx: f32, new_vy: f32) {
        if let ActionPayload::Drop { vx, vy, .. } = &mut self.runner.active.payload {
            *vx = new_vx;
            *vy = new_vy;
        }
    }

    pub(crate) fn force_behavior_for_test(
        &mut self,
        behavior: Behavior,
        now: MonoMs,
        ctx: &Context,
    ) {
        self.enter_step(
            PlanStep::new(behavior, ActionPayload::None, StepFail::Abort),
            now,
            ctx,
        );
    }

    pub(crate) fn walk_target_for_test(&self) -> Option<(Option<MonoMs>, Point)> {
        self.runner
            .active
            .walk_target()
            .map(|target| (self.runner.active.started, target))
    }
}
