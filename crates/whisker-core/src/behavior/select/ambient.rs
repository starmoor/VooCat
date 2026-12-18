//! 行为层的自主日常候选抽样、多样性调制、回窝睡眠计划编排与安静策略判定。

use crate::apps::Category;
use crate::terrain::{plan_jump_route_to_with_max_hops, win_to_foot};

use super::super::{
    AmbientAction, Behavior, BehaviorState, Context, MonoMs, Point, WanderFrequency,
    affect_weight_multiplier, clamp_point,
    geom::try_current_platform,
    modulate::{VARIETY_PENALTY, VARIETY_WINDOW_MS, sleep_action_factor, within_ms},
    obstacle,
    spec::AmbientPolicy,
    state::{ActionPayload, PlanStep, StepFail, WalkPurpose},
};

/// 散步到期但未抽中时的重试间隔范围（毫秒），避免每帧重掷或把 Rare 拉长一倍。
const WANDER_RETRY_MIN_MS: u64 = 4000;
const WANDER_RETRY_MAX_MS: u64 = 12_000;
/// 刚完成睡觉/进食/落地后的理毛加权窗口（毫秒）。
const GROOM_BOOST_WINDOW_MS: u64 = 60_000;

/// 当前台非静默（全屏或会议）焦点处于阅读或影音类目时返回 `true`。
pub(super) fn is_passive_focus(ctx: &Context) -> bool {
    let cat = ctx.perception.focus.as_ref().map(|f| f.category);
    !ctx.perception.is_quiet() && matches!(cat, Some(Category::Reading | Category::Media))
}

/// 非静默（全屏或会议）阅读/影音场景下对 `Walk`/`Jump` 的自主权重因子；其余动作与类目恒为 `1.0`。
pub(in super::super) fn focus_ambient_factor(ctx: &Context, action: AmbientAction) -> f32 {
    match (is_passive_focus(ctx), action) {
        (true, AmbientAction::Walk) => 0.50,
        (true, AmbientAction::Jump) => 0.40,
        _ => 1.0,
    }
}

impl BehaviorState {
    /// 在自主日常候选池 `{Walk(Wander), Jump, Groom, Yawn, Idle}` 中按调制权重抽样。
    pub(super) fn roll_ambient(
        &mut self,
        now: MonoMs,
        ctx: &Context,
        quiet: bool,
        wander_due: bool,
    ) {
        let mut candidates: [(Behavior, f64); 5] = [(Behavior::Idle, 0.0); 5];
        let mut count = 0usize;
        let mut total = 0.0f64;
        let mut push = |behavior: Behavior, score: f32| {
            if score.is_finite() && score > 0.0 && count < candidates.len() {
                let w = f64::from(score);
                candidates[count] = (behavior, w);
                count += 1;
                total += w;
            }
        };

        let phase = self.day_phase();
        let cfac = |a: AmbientAction| {
            sleep_action_factor(a, ctx.needs.fatigue, phase)
                * affect_weight_multiplier(ctx.affect, a.behavior())
        };
        let ffac = |a: AmbientAction| focus_ambient_factor(ctx, a);
        let variety = |b: Behavior| -> f32 {
            if ctx.use_fixed_action_weights {
                1.0
            } else {
                self.variety_factor(b, now)
            }
        };
        let can_dnd_walk = !ctx.do_not_disturb || ctx.dnd_span.is_some();
        if wander_due && !quiet && can_dnd_walk && self.wander != WanderFrequency::Off {
            let a = AmbientAction::Walk;
            let w = ctx.action_weights.walk * variety(Behavior::Walk);
            push(Behavior::Walk, w * cfac(a) * ffac(a));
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
            let a = AmbientAction::Jump;
            let w = ctx.action_weights.jump * variety(Behavior::Jump);
            push(Behavior::Jump, w * cfac(a) * ffac(a));
        }
        if (!quiet || Behavior::Groom.spec().allow_in_quiet)
            && self.runner.cooldowns.is_action_ready(Behavior::Groom, now)
        {
            let w = ctx.action_weights.groom * self.groom_weight_factor(now, ctx);
            push(Behavior::Groom, w * cfac(AmbientAction::Groom));
        }
        if (!quiet || Behavior::Yawn.spec().allow_in_quiet)
            && self.runner.cooldowns.is_action_ready(Behavior::Yawn, now)
        {
            let w = ctx.action_weights.yawn * variety(Behavior::Yawn);
            push(Behavior::Yawn, w * cfac(AmbientAction::Yawn));
        }
        push(
            Behavior::Idle,
            ctx.action_weights.idle * cfac(AmbientAction::Idle),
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

    pub(in super::super) fn variety_factor(&self, behavior: Behavior, now: MonoMs) -> f32 {
        match self.runner.last_non_idle {
            Some((last, at)) if last == behavior && within_ms(Some(at), now, VARIETY_WINDOW_MS) => {
                VARIETY_PENALTY
            }
            _ => 1.0,
        }
    }

    pub(in super::super) fn recent_groom_trigger(&self, now: MonoMs) -> bool {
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
    pub(super) fn start_sleep_plan(&mut self, now: MonoMs, ctx: &Context) {
        self.runner.plan.clear();
        let mut target: Point = clamp_point(self.nest, &ctx.work, &ctx.window);
        // 兼容旧版存档（R9b 窝底留白 24px）或外部 restore 留下的非地面 y，防止 grounded_bounds 锁死 y 导致 Walk(Nest) 永不抵达。
        target.y = super::super::floor_y(&ctx.work, &ctx.window);
        let walk_step = PlanStep::new(
            Behavior::Walk,
            ActionPayload::walk(target, WalkPurpose::Nest),
            StepFail::Abort,
        );
        let sleep_step = PlanStep::new(Behavior::Sleep, ActionPayload::None, StepFail::Abort);
        let yawn_pct = super::super::modulate::sleep_yawn_pct(ctx.needs.fatigue, self.day_phase());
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

    pub(in super::super) fn ambient_policy(&self, ctx: &Context) -> AmbientPolicy {
        if ctx.perception.is_quiet() {
            AmbientPolicy::Quiet
        } else {
            AmbientPolicy::Normal
        }
    }
}
