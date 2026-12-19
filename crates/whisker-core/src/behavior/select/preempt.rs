//! 行为层运行中抢占检查：限定在 `{Idle, Walk(Wander), Watch}` 范围内处理睡眠、追鼠标、注视与同伴打招呼抢占。

use super::super::{
    Behavior, BehaviorState, Context, MonoMs,
    geom::nearest_peer,
    spec::{AmbientPolicy, Priority, can_interrupt},
    state::{ActionPayload, PlanStep, StepFail, WalkPurpose},
};

impl BehaviorState {
    /// 步骤 4：运行中抢占检查，严格限定在 `{Idle, Walk(Wander), Watch}`。
    pub(in super::super) fn check_preempt(
        &mut self,
        now: MonoMs,
        ctx: &Context,
        policy: AmbientPolicy,
    ) {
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
}
