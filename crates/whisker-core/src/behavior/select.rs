//! 行为层的同帧仲裁、待办请求消费、睡眠计划编排与加权自主调度。
//! 子模块导航：自主候选与睡眠计划 `ambient`。

mod ambient;
pub(super) use ambient::focus_ambient_factor;
#[cfg(test)]
mod focus_quiet_tests;

use super::{
    Behavior, BehaviorState, Context, IDLE_MAX_EXTRA_MS, IDLE_MIN_MS, MonoMs, TYPE_MIN_ACTIVE_MS,
    WanderFrequency,
    geom::nearest_peer,
    modulate::within_ms,
    spec::{AmbientPolicy, Priority, can_interrupt},
    state::{ActionPayload, ActionRequest, PlanStep, StepFail, WalkPurpose},
};

impl BehaviorState {
    /// 收到外部 `Perform` 请求：检查白名单与打断契约，暂不可切时写入单槽待办。
    pub(super) fn submit_external(&mut self, behavior: Behavior, now: MonoMs, ctx: &Context) {
        if !behavior.spec().external_allowed {
            return;
        }
        let req = ActionRequest::new(behavior, now);
        if self.try_apply_request(req, now, ctx) {
            self.runner.pending = None;
        } else if self.runner.active.effective_priority() < Priority::Physical {
            self.runner.pending = Some(req);
        }
    }

    /// 尝试消费单槽待办请求，过期自动丢弃。
    pub(super) fn drain_pending(&mut self, now: MonoMs, ctx: &Context) {
        let Some(req) = self.runner.pending else {
            return;
        };
        if req.is_expired(now) {
            self.runner.pending = None;
            return;
        }
        if self.try_apply_request(req, now, ctx) {
            self.runner.pending = None;
        }
    }

    fn try_apply_request(&mut self, req: ActionRequest, now: MonoMs, ctx: &Context) -> bool {
        if !req.behavior.spec().external_allowed {
            return true;
        }
        let active = &self.runner.active;
        if active.effective_priority() >= Priority::Physical {
            return false;
        }
        if active.behavior == Behavior::Sleep {
            self.wake(now, ctx);
        }
        let active = &self.runner.active;
        let spec = active.behavior.spec();
        let elapsed = active.elapsed_ms(now);
        if can_interrupt(
            spec.interrupt,
            active.effective_priority(),
            elapsed,
            spec.min_commit_ms,
            Priority::Reactive,
        ) {
            let payload = self.default_payload(req.behavior, now);
            self.runner.plan.clear();
            self.enter_step(
                PlanStep::new(req.behavior, payload, StepFail::Abort),
                now,
                ctx,
            );
            true
        } else {
            false
        }
    }

    /// 为外部触发的动作生成默认负载。
    fn default_payload(&mut self, behavior: Behavior, now: MonoMs) -> ActionPayload {
        match behavior {
            Behavior::Groom => ActionPayload::Groom {
                style: self.roll_groom_style_at(now),
            },
            _ => ActionPayload::None,
        }
    }

    /// 校验某个计划步骤此刻是否满足启动前提。
    pub(super) fn can_start(&self, step: &PlanStep) -> bool {
        let for_sleep = self.runner.plan.last_behavior() == Some(Behavior::Sleep);
        match (&step.behavior, &step.payload) {
            (Behavior::Sleep, _) => self.wants_sleep,
            (
                Behavior::Walk,
                ActionPayload::Walk {
                    purpose: WalkPurpose::Nest,
                    ..
                },
            ) => self.wants_sleep,
            (
                Behavior::Walk,
                ActionPayload::Walk {
                    purpose: WalkPurpose::JumpApproach,
                    ..
                },
            ) if for_sleep => self.wants_sleep,
            (Behavior::Jump, _) if for_sleep => self.wants_sleep,
            _ => true,
        }
    }

    /// 弹出并尝试执行 `ActionPlan` 下一步；队列空时转入 `select_next`。
    pub(super) fn advance_plan_or_select(&mut self, now: MonoMs, ctx: &Context) {
        while let Some(step) = self.runner.plan.pop() {
            if self.can_start(&step) {
                self.enter_step(step, now, ctx);
                return;
            }
            if step.on_fail == StepFail::Abort {
                self.runner.plan.clear();
                break;
            }
        }
        self.select_next(now, ctx, false);
    }

    /// 步骤 4：运行中抢占检查，严格限定在 `{Idle, Walk(Wander), Watch}`。
    pub(super) fn check_preempt(&mut self, now: MonoMs, ctx: &Context, policy: AmbientPolicy) {
        if self.dizzy.is_active() {
            return;
        }
        let quiet = policy == AmbientPolicy::Quiet;
        let current = self.runner.active.behavior;
        let is_wander = matches!(
            (&current, &self.runner.active.payload),
            (
                Behavior::Walk,
                ActionPayload::Walk {
                    purpose: WalkPurpose::Wander,
                    ..
                }
            )
        );
        // 安静或免打扰模式下，正在盯鼠标优雅退回发呆。
        let dnd = ctx.do_not_disturb;
        if (quiet || dnd) && current == Behavior::Watch {
            self.runner.plan.clear();
            self.enter_idle(now);
            return;
        }
        if !matches!(current, Behavior::Idle | Behavior::Watch) && !is_wander {
            return;
        }
        let spec = current.spec();
        let cur_prio = self.runner.active.effective_priority();
        let elapsed = self.runner.active.elapsed_ms(now);

        if self.wants_sleep
            && self.runner.plan.last_behavior() != Some(Behavior::Sleep)
            && can_interrupt(
                spec.interrupt,
                cur_prio,
                elapsed,
                spec.min_commit_ms,
                Priority::Routine,
            )
        {
            self.start_sleep_plan(now, ctx);
            return;
        }
        if !quiet
            && !dnd
            && self.interest >= 1.0
            && ctx.perception.input_available
            && can_interrupt(
                spec.interrupt,
                cur_prio,
                elapsed,
                spec.min_commit_ms,
                Priority::Reactive,
            )
        {
            self.runner.plan.clear();
            self.enter_step(
                PlanStep::new(Behavior::ChaseCursor, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
            return;
        }
        if !quiet
            && !dnd
            && current != Behavior::Watch
            && self.interest > 0.25
            && ctx.perception.input_available
            && can_interrupt(
                spec.interrupt,
                cur_prio,
                elapsed,
                spec.min_commit_ms,
                Priority::Reactive,
            )
        {
            self.runner.plan.clear();
            self.enter_step(
                PlanStep::new(Behavior::Watch, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
            return;
        }
        if !quiet
            && !dnd
            && self.runner.cooldowns.is_peer_ready(now)
            && can_interrupt(
                spec.interrupt,
                cur_prio,
                elapsed,
                spec.min_commit_ms,
                Priority::Social,
            )
            && let Some(peer) = nearest_peer(ctx)
        {
            let id = peer.id.clone();
            let head = peer.head;
            self.facing_left = head.x < ctx.window.center().x;
            self.runner.plan.clear();
            self.enter_step(
                PlanStep::new(
                    Behavior::Greet,
                    ActionPayload::Peer {
                        id,
                        last_head: head,
                    },
                    StepFail::Abort,
                ),
                now,
                ctx,
            );
        }
    }

    /// 步骤 5：从 `Idle` 或计划结束时挑选下一个动作。
    pub(super) fn select_next(&mut self, now: MonoMs, ctx: &Context, idle_expired: bool) {
        if self.dizzy.is_active() {
            if self.current != Behavior::Idle {
                self.enter_idle(now);
            }
            return;
        }
        let quiet = self.ambient_policy(ctx) == AmbientPolicy::Quiet;
        let dnd = ctx.do_not_disturb;
        if self.wants_sleep {
            self.start_sleep_plan(now, ctx);
            return;
        }
        if !quiet && !dnd && self.interest >= 1.0 && ctx.perception.input_available {
            self.enter_step(
                PlanStep::new(Behavior::ChaseCursor, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
            return;
        }
        if !quiet && !dnd && self.interest > 0.25 && ctx.perception.input_available {
            self.enter_step(
                PlanStep::new(Behavior::Watch, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
            return;
        }
        if !quiet
            && !dnd
            && self.runner.cooldowns.is_peer_ready(now)
            && let Some(peer) = nearest_peer(ctx)
        {
            let id = peer.id.clone();
            let head = peer.head;
            self.facing_left = head.x < ctx.window.center().x;
            self.enter_step(
                PlanStep::new(
                    Behavior::Greet,
                    ActionPayload::Peer {
                        id,
                        last_head: head,
                    },
                    StepFail::Abort,
                ),
                now,
                ctx,
            );
            return;
        }
        if !quiet
            && !ambient::is_passive_focus(ctx)
            && self.active_ms >= TYPE_MIN_ACTIVE_MS
            && self.runner.cooldowns.is_action_ready(Behavior::Type, now)
            && idle_expired
        {
            self.enter_step(
                PlanStep::new(Behavior::Type, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
            return;
        }
        if idle_expired
            && self.runner.cooldowns.is_action_ready(Behavior::Knead, now)
            && within_ms(self.last_pet_at, now, super::KNEAD_PET_WINDOW_MS)
            && ctx.needs.happiness >= 60.0
        {
            self.enter_step(
                PlanStep::new(Behavior::Knead, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
            return;
        }
        if self.current != Behavior::Idle {
            self.enter_idle(now);
            return;
        }
        let wander_due = !quiet
            && self.wander != WanderFrequency::Off
            && self.wander_idle_ms >= self.wander_target_ms;
        if idle_expired {
            let extra = self.next_rand() % IDLE_MAX_EXTRA_MS;
            self.runner.active.deadline = Some(MonoMs(now.0.saturating_add(IDLE_MIN_MS + extra)));
        }
        if !idle_expired && !wander_due {
            return;
        }
        self.roll_ambient(now, ctx, quiet, wander_due);
    }
}
