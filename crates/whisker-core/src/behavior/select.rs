//! 行为层的同帧仲裁、待办请求消费、睡眠计划编排与加权自主调度。

use crate::terrain::{plan_jump_route_to_with_max_hops, win_to_foot};

use super::{
    Behavior, BehaviorState, Context, IDLE_MAX_EXTRA_MS, IDLE_MIN_MS, MonoMs, Point,
    TYPE_MIN_ACTIVE_MS, WanderFrequency, clamp_point,
    geom::{nearest_peer, try_current_platform},
    modulate::{VARIETY_PENALTY, VARIETY_WINDOW_MS, within_ms},
    obstacle,
    spec::{AmbientPolicy, Priority, can_interrupt},
    state::{ActionPayload, ActionRequest, PlanStep, StepFail, WalkPurpose},
};
/// 散步到期但未抽中时的重试间隔范围（毫秒），避免每帧重掷或把 Rare 拉长一倍。
const WANDER_RETRY_MIN_MS: u64 = 4000;
const WANDER_RETRY_MAX_MS: u64 = 12_000;
/// 刚完成睡觉/进食/落地后的理毛加权窗口（毫秒）。
const GROOM_BOOST_WINDOW_MS: u64 = 60_000;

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

    /// 在自主日常候选池 `{Walk(Wander), Jump, Groom, Yawn, Idle}` 中按调制权重抽样。
    fn roll_ambient(&mut self, now: MonoMs, ctx: &Context, quiet: bool, wander_due: bool) {
        let mut candidates: [(Behavior, f64); 5] = [(Behavior::Idle, 0.0); 5];
        let mut count = 0usize;
        let mut total = 0.0f64;
        let mut push = |behavior: Behavior, score: f32| {
            let w = if score.is_finite() && score > 0.0 {
                f64::from(score)
            } else {
                0.0
            };
            if w > 0.0 && count < candidates.len() {
                candidates[count] = (behavior, w);
                count += 1;
                total += w;
            }
        };

        let phase = self.day_phase();
        let cfac = |a: super::AmbientAction| {
            super::modulate::sleep_action_factor(a, ctx.needs.fatigue, phase)
                * super::affect_weight_multiplier(ctx.affect, a.behavior())
        };
        let variety = |b: Behavior| -> f32 {
            if ctx.use_fixed_action_weights {
                1.0
            } else {
                self.variety_factor(b, now)
            }
        };
        let can_dnd_walk = !ctx.do_not_disturb || ctx.dnd_span.is_some();
        if wander_due && !quiet && can_dnd_walk && self.wander != WanderFrequency::Off {
            push(
                Behavior::Walk,
                ctx.action_weights.walk
                    * variety(Behavior::Walk)
                    * cfac(super::AmbientAction::Walk),
            );
        }
        let jump_cands = if !quiet
            && !ctx.do_not_disturb
            && ctx.window_terrain
            && self.wander != WanderFrequency::Off
            && ctx.needs.fatigue <= 75.0
            && self.runner.cooldowns.is_action_ready(Behavior::Jump, now)
        {
            self.autonomous_jump_candidates(now, ctx)
        } else {
            Vec::new()
        };
        if !jump_cands.is_empty() {
            push(
                Behavior::Jump,
                ctx.action_weights.jump
                    * variety(Behavior::Jump)
                    * cfac(super::AmbientAction::Jump),
            );
        }
        if (!quiet || Behavior::Groom.spec().allow_in_quiet)
            && self.runner.cooldowns.is_action_ready(Behavior::Groom, now)
        {
            push(
                Behavior::Groom,
                ctx.action_weights.groom
                    * self.groom_weight_factor(now, ctx)
                    * cfac(super::AmbientAction::Groom),
            );
        }
        if (!quiet || Behavior::Yawn.spec().allow_in_quiet)
            && self.runner.cooldowns.is_action_ready(Behavior::Yawn, now)
        {
            push(
                Behavior::Yawn,
                ctx.action_weights.yawn
                    * variety(Behavior::Yawn)
                    * cfac(super::AmbientAction::Yawn),
            );
        }
        push(
            Behavior::Idle,
            ctx.action_weights.idle * cfac(super::AmbientAction::Idle),
        );

        let chosen = if count == 0 || total <= 0.0 {
            Behavior::Idle
        } else {
            let target = self.next_unit_f64() * total;
            let mut acc = 0.0;
            let mut pick = candidates[count - 1].0;
            for &(behavior, weight) in &candidates[..count] {
                acc += weight;
                if target < acc {
                    pick = behavior;
                    break;
                }
            }
            pick
        };

        if chosen == Behavior::Jump && self.pick_and_start_autonomous_jump(&jump_cands, now, ctx) {
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
            return;
        }
        if chosen == Behavior::Walk {
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
            let r = self.next_rand();
            let target = self.wander.pick_target(ctx, r);
            self.enter_step(
                PlanStep::new(
                    Behavior::Walk,
                    ActionPayload::walk(target, WalkPurpose::Wander),
                    StepFail::Abort,
                ),
                now,
                ctx,
            );
            return;
        }
        if wander_due {
            // 散步到期但本次抽中其他动作或继续发呆，设一个短回退避免每帧重掷。
            self.wander_idle_ms = 0;
            self.wander_target_ms =
                (self.roll_wander_target() / 4).clamp(WANDER_RETRY_MIN_MS, WANDER_RETRY_MAX_MS);
        }
        match chosen {
            Behavior::Groom => {
                let style = self.roll_groom_style_at(now);
                self.enter_step(
                    PlanStep::new(
                        Behavior::Groom,
                        ActionPayload::Groom { style },
                        StepFail::Abort,
                    ),
                    now,
                    ctx,
                );
            }
            Behavior::Yawn => {
                self.enter_step(
                    PlanStep::new(Behavior::Yawn, ActionPayload::None, StepFail::Abort),
                    now,
                    ctx,
                );
            }
            _ => {}
        }
    }

    pub(super) fn variety_factor(&self, behavior: Behavior, now: MonoMs) -> f32 {
        match self.runner.last_non_idle {
            Some((last, at)) if last == behavior && within_ms(Some(at), now, VARIETY_WINDOW_MS) => {
                VARIETY_PENALTY
            }
            _ => 1.0,
        }
    }

    pub(super) fn recent_groom_trigger(&self, now: MonoMs) -> bool {
        within_ms(self.last_eat_at, now, GROOM_BOOST_WINDOW_MS)
            || within_ms(
                self.runner.cooldowns.last_completed_at(Behavior::Sleep),
                now,
                GROOM_BOOST_WINDOW_MS,
            )
            || within_ms(
                self.runner.cooldowns.last_completed_at(Behavior::Drop),
                now,
                GROOM_BOOST_WINDOW_MS,
            )
    }

    /// 编排回窝睡觉计划：地面走 `Plan[Yawn?, Walk(Nest), Sleep]`；窗顶优先 `Plan[Walk(takeoff)?, Jump(WorkFloor), Walk(Nest), Sleep]`，够不到则原地 `Plan[Yawn?, Sleep]`（不覆写窝坐标）。
    fn start_sleep_plan(&mut self, now: MonoMs, ctx: &Context) {
        self.runner.plan.clear();
        let mut target: Point = clamp_point(self.nest, &ctx.work, &ctx.window);
        // 兼容旧版存档（R9b 窝底留白 24px）或外部 restore 留下的非地面 y，防止 grounded_bounds 锁死 y 导致 Walk(Nest) 永不抵达。
        target.y = super::floor_y(&ctx.work, &ctx.window);
        let walk_step = PlanStep::new(
            Behavior::Walk,
            ActionPayload::walk(target, WalkPurpose::Nest),
            StepFail::Abort,
        );
        let sleep_step = PlanStep::new(Behavior::Sleep, ActionPayload::None, StepFail::Abort);
        let yawn_pct = super::modulate::sleep_yawn_pct(ctx.needs.fatigue, self.day_phase());
        let insert_yawn = ctx.needs.fatigue >= 75.0 || (self.next_rand() % 100) < yawn_pct;

        let sleep_in_place = |this: &mut Self, yawn: bool, step: PlanStep| {
            if yawn {
                let _ = this.runner.plan.push(step);
                this.enter_step(
                    PlanStep::new(Behavior::Yawn, ActionPayload::None, StepFail::Abort),
                    now,
                    ctx,
                );
            } else {
                this.enter_step(step, now, ctx);
            }
        };
        let nest_foot = win_to_foot(target, &ctx.window, ctx.scale);
        if ctx.do_not_disturb {
            let in_span = ctx
                .dnd_span
                .is_some_and(|(lo, hi)| nest_foot.x >= lo && nest_foot.x <= hi);
            if !in_span || ctx.support.is_some_and(|s| !s.is_work_floor()) {
                sleep_in_place(self, insert_yawn, sleep_step);
                return;
            }
        }
        if ctx.support.is_some_and(|s| !s.is_work_floor()) {
            let cur_foot = win_to_foot(
                Point::new(ctx.window.x, ctx.window.y),
                &ctx.window,
                ctx.scale,
            );
            if let Some(cur) = try_current_platform(ctx)
                && let Some(route) = plan_jump_route_to_with_max_hops(
                    obstacle::route_query(ctx, cur, cur_foot.x, now, true),
                    ctx.terrain.work_floor().id,
                    Some(nest_foot.x),
                    ctx.max_jump_hops,
                )
                && self.begin_jump_route(
                    route.hops(),
                    now,
                    ctx,
                    Some(walk_step.clone()),
                    Some(sleep_step.clone()),
                )
            {
                return;
            }
            // 窗顶经安全边缘与稳定中转窗均够不到地面：原地打盹，绝不沿空走到 self.nest。
            sleep_in_place(self, insert_yawn, sleep_step);
            return;
        }

        if insert_yawn {
            let _ = self.runner.plan.push(walk_step);
            let _ = self.runner.plan.push(sleep_step);
            self.enter_step(
                PlanStep::new(Behavior::Yawn, ActionPayload::None, StepFail::Abort),
                now,
                ctx,
            );
        } else {
            let _ = self.runner.plan.push(sleep_step);
            self.enter_step(walk_step, now, ctx);
        }
    }

    pub(super) fn ambient_policy(&self, ctx: &Context) -> AmbientPolicy {
        if ctx.perception.has_fullscreen() {
            AmbientPolicy::Quiet
        } else {
            AmbientPolicy::Normal
        }
    }
}
