//! 自主跳跃候选抽样、落点微抖动与单跳/多跳路线编排。

use crate::terrain::{
    JUMP_APPROACH_TOL, JUMP_LAND_JITTER, JumpCandidate, JumpKind, SurfaceId,
    classify_jump_with_envelope, foot_to_win, is_contiguous, reachable_remapped_jumps, scale_px,
    win_to_foot,
};

use super::super::{geom::try_current_platform, jump_exec::validate_jump_launch, *};
use super::RECENT_SURFACE_PENALTY;

impl BehaviorState {
    pub(in crate::behavior) fn autonomous_jump_candidates(
        &self,
        now: MonoMs,
        ctx: &Context,
    ) -> Vec<JumpCandidate> {
        let Some(cur) = try_current_platform(ctx) else {
            return Vec::new();
        };
        let cur_foot = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        );
        reachable_remapped_jumps(obstacle::route_query(ctx, cur, cur_foot.x, now, true), None)
    }

    pub(in crate::behavior) fn pick_and_start_autonomous_jump(
        &mut self,
        cands: &[JumpCandidate],
        now: MonoMs,
        ctx: &Context,
    ) -> bool {
        if cands.is_empty() {
            return false;
        }
        let weights: Vec<f64> = cands
            .iter()
            .map(|c| {
                let recency = if self.recent_surfaces.visited_recently(c.target, now) {
                    RECENT_SURFACE_PENALTY
                } else {
                    1.0
                };
                // 在地面时略偏向跳上窗顶，在窗顶时保持均衡。
                let bonus = if ctx.support.is_none_or(SurfaceId::is_work_floor)
                    && !c.target.is_work_floor()
                {
                    1.4
                } else {
                    1.0
                };
                recency * bonus
            })
            .collect();
        let total: f64 = weights.iter().sum();
        let mut pick = cands[0];
        if total > 0.0 {
            let roll = self.next_unit_f64() * total;
            let mut acc = 0.0;
            for (c, w) in cands.iter().zip(weights) {
                acc += w;
                if roll < acc {
                    pick = *c;
                    break;
                }
            }
        }
        let jittered = self.jitter_land_x(pick, ctx);
        self.begin_jump_plan(pick, jittered, now, ctx, None, None)
    }

    fn jitter_land_x(&mut self, cand: JumpCandidate, ctx: &Context) -> i32 {
        let Some(dst) = ctx.terrain.find_platform(cand.target, cand.land_x) else {
            return cand.land_x;
        };
        let Some(cur) = try_current_platform(ctx) else {
            return cand.land_x;
        };
        let s = f64::from(safe_scale(ctx.scale));
        let radius = (f64::from(JUMP_LAND_JITTER) * s).round();
        let delta = ((self.next_unit_f64() * 2.0 - 1.0) * radius).round() as i32;
        let candidate_x = dst.clamp_x(cand.land_x.saturating_add(delta));
        let same_surface = dst.id == cur.id;
        let contiguous = is_contiguous(cur, dst);
        let dx = (i64::from(candidate_x) - i64::from(cand.takeoff_x)).abs() as f64 / s;
        let up = (i64::from(cur.y) - i64::from(dst.y)) as f64 / s;
        let env = obstacle::jump_envelope(ctx);
        let kind = classify_jump_with_envelope(dx, up, same_surface, contiguous, env);
        let down_ok = kind != Some(JumpKind::JumpDown)
            || obstacle::is_jump_down_landing_clear(&cur, &dst, candidate_x, ctx);
        if kind.is_some()
            && down_ok
            && solve_parabola(
                Point::new(cand.takeoff_x, cur.y),
                Point::new(candidate_x, dst.y),
                ctx.work.y,
                ctx.scale,
            )
            .is_some()
        {
            candidate_x
        } else {
            cand.land_x
        }
    }

    /// 编排单跳 `[Walk(JumpApproach)?, Jump, tail?, tail2?]`；委托给 `begin_jump_route`。
    pub(in crate::behavior) fn begin_jump_plan(
        &mut self,
        mut cand: JumpCandidate,
        land_x: i32,
        now: MonoMs,
        ctx: &Context,
        tail: Option<PlanStep>,
        tail2: Option<PlanStep>,
    ) -> bool {
        cand.land_x = land_x;
        self.begin_jump_route(&[cand], now, ctx, tail, tail2)
    }

    /// 编排连续多跳 `[Walk(JumpApproach)?, Jump, ..., tail?, tail2?]`；所有助跑与跳跃均设 `StepFail::Abort`。
    /// 清空旧队列前预检每一跳抛物线与总步数上限，仅在真正进入首步时返回 `true`。
    pub(in crate::behavior) fn begin_jump_route(
        &mut self,
        legs: &[JumpCandidate],
        now: MonoMs,
        ctx: &Context,
        tail: Option<PlanStep>,
        tail2: Option<PlanStep>,
    ) -> bool {
        if legs.is_empty() {
            return false;
        }
        let Some(cur) = try_current_platform(ctx) else {
            return false;
        };
        let cur_foot = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        );
        let tol = i64::from(scale_px(JUMP_APPROACH_TOL, ctx.scale));
        let mut steps = Vec::with_capacity(legs.len() * 2 + 2);
        let mut from_surface = cur.id;
        let mut from_x = cur_foot.x;
        let mut from_y = cur.y;

        for (idx, &leg) in legs.iter().enumerate() {
            let p0 = Point::new(leg.takeoff_x, from_y);
            let p1 = Point::new(leg.land_x, leg.land_y);
            if solve_parabola(p0, p1, ctx.work.y, ctx.scale).is_none() {
                return false;
            }
            let plan = JumpPlan {
                kind: leg.kind,
                target: leg.target,
                target_seg: leg.target_seg,
                takeoff_x: leg.takeoff_x,
                land_foot: p1,
            };
            let planned_state = JumpState::planned(plan, from_surface);
            let need_approach = if idx == 0 {
                (i64::from(leg.takeoff_x) - i64::from(from_x)).abs() > tol
                    || validate_jump_launch(ctx, &planned_state).is_none()
            } else {
                leg.takeoff_x != from_x
            };
            if need_approach {
                let walk_win = clamp_point(
                    foot_to_win(Point::new(leg.takeoff_x, from_y), &ctx.window, ctx.scale),
                    &ctx.work,
                    &ctx.window,
                );
                steps.push(PlanStep::new(
                    Behavior::Walk,
                    ActionPayload::walk(walk_win, WalkPurpose::JumpApproach),
                    StepFail::Abort,
                ));
            }
            steps.push(PlanStep::new(
                Behavior::Jump,
                ActionPayload::Jump(planned_state),
                StepFail::Abort,
            ));
            from_surface = leg.target;
            from_x = leg.land_x;
            from_y = leg.land_y;
        }
        if let Some(s) = tail {
            steps.push(s);
        }
        if let Some(s) = tail2 {
            steps.push(s);
        }
        if steps.len() > MAX_PLAN_STEPS + 1 {
            return false;
        }
        let mut iter = steps.into_iter();
        let Some(first) = iter.next() else {
            return false;
        };
        let expected = first.behavior;
        self.runner.plan.clear();
        for step in iter {
            let _ = self.runner.plan.push(step);
        }
        self.enter_step(first, now, ctx);
        self.current == expected
    }
}
