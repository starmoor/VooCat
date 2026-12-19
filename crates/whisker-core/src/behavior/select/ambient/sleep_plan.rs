//! 回窝睡眠计划编排：处理地面回窝、窗顶经跳路线回窝与免打扰原地打盹回退。

use crate::terrain::{plan_jump_route_to_with_max_hops, win_to_foot};

use super::super::super::{
    Behavior, BehaviorState, Context, MonoMs, Point, clamp_point,
    geom::try_current_platform,
    obstacle,
    state::{ActionPayload, PlanStep, StepFail, WalkPurpose},
};

impl BehaviorState {
    /// 编排回窝睡觉计划：地面走 `Plan[Yawn?, Walk(Nest), Sleep]`；窗顶优先 `Plan[Walk(takeoff)?, Jump(WorkFloor), Walk(Nest), Sleep]`，够不到则原地 `Plan[Yawn?, Sleep]`（不覆写窝坐标）。
    pub(in super::super) fn start_sleep_plan(&mut self, now: MonoMs, ctx: &Context) {
        self.runner.plan.clear();
        let mut target: Point = clamp_point(self.nest, &ctx.work, &ctx.window);
        // 兼容旧版存档（R9b 窝底留白 24px）或外部 restore 留下的非地面 y，防止 grounded_bounds 锁死 y 导致 Walk(Nest) 永不抵达。
        target.y = super::super::super::floor_y(&ctx.work, &ctx.window);
        let walk_step = PlanStep::new(
            Behavior::Walk,
            ActionPayload::walk(target, WalkPurpose::Nest),
            StepFail::Abort,
        );
        let sleep_step = PlanStep::new(Behavior::Sleep, ActionPayload::None, StepFail::Abort);
        let yawn_pct =
            super::super::super::modulate::sleep_yawn_pct(ctx.needs.fatigue, self.day_phase());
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
}
