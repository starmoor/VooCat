//! 跳跃状态查询、手动/自主跳跃抽样与单跳/多跳路线编排。

use std::fmt;

use crate::terrain::{
    JUMP_APPROACH_TOL, JUMP_LAND_JITTER, JumpCandidate, JumpKind, JumpRoute, SurfaceId,
    classify_jump_with_envelope, foot_to_win, is_contiguous,
    plan_jump_route_to_with_max_hops as route_to, plan_jump_routes_with_max_hops as all_routes,
    reachable_remapped_jumps, scale_px, win_to_foot,
};

use super::{geom::try_current_platform, jump_exec::validate_jump_launch, *};

/// 自主跳跃冷却时长（毫秒）。
pub(super) const JUMP_COOLDOWN_MS: u64 = 18_000;
const RECENT_SURFACE_PENALTY: f64 = 0.2;

/// 跳跃请求被拒绝的结构化原因（无堆分配，`Display` 保持既有中文提示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JumpRejectReason {
    Onboard,
    Departing,
    DoNotDisturb,
    PrivacyCover,
    PhysicalActive,
    SupportLost,
    NoTarget,
    NoArc,
    NoWindow,
    EnvelopeOut,
    HigherEnvelopeOut,
    AlreadyHighest,
}

impl JumpRejectReason {
    /// 全部拒绝原因枚举，供契约测试与序列化核对。
    pub const ALL: [Self; 12] = [
        Self::Onboard,
        Self::Departing,
        Self::DoNotDisturb,
        Self::PrivacyCover,
        Self::PhysicalActive,
        Self::SupportLost,
        Self::NoTarget,
        Self::NoArc,
        Self::NoWindow,
        Self::EnvelopeOut,
        Self::HigherEnvelopeOut,
        Self::AlreadyHighest,
    ];

    /// 稳定机器可读的 `snake_case` 拒绝码。
    pub const fn code(self) -> &'static str {
        match self {
            Self::Onboard => "onboard",
            Self::Departing => "departing",
            Self::DoNotDisturb => "do_not_disturb",
            Self::PrivacyCover => "privacy_cover",
            Self::PhysicalActive => "physical_active",
            Self::SupportLost => "support_lost",
            Self::NoTarget => "no_target",
            Self::NoArc => "no_arc",
            Self::NoWindow => "no_window",
            Self::EnvelopeOut => "envelope_out",
            Self::HigherEnvelopeOut => "higher_envelope_out",
            Self::AlreadyHighest => "already_highest",
        }
    }

    /// 面向用户与日志的中文拒绝原因。
    pub const fn message(self) -> &'static str {
        match self {
            Self::Onboard => "开箱流程中无法跳跃",
            Self::Departing => "退出演出期间无法跳跃",
            Self::DoNotDisturb => "免打扰模式已开启，无法跳跃",
            Self::PrivacyCover => "捂眼或密码框聚焦期间无法跳跃",
            Self::PhysicalActive => "当前处于物理强制态，无法发起跳跃",
            Self::SupportLost => "当前支撑面已失效，无法发起跳跃",
            Self::NoTarget => "当前没有可达的跳跃目标平台",
            Self::NoArc => "目标跳跃抛物线无合法解",
            Self::NoWindow => "当前没有可跳的窗口",
            Self::EnvelopeOut => "窗口超出跳跃范围",
            Self::HigherEnvelopeOut => "更高窗口超出跳跃范围",
            Self::AlreadyHighest => "当前已在最高窗口",
        }
    }
}

impl fmt::Display for JumpRejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for JumpRejectReason {}

impl BehaviorState {
    pub fn is_jump_in_flight(&self) -> bool {
        matches!(
            self.runner.active.payload,
            ActionPayload::Jump(JumpState {
                phase: JumpPhase::Flight,
                ..
            })
        )
    }

    pub fn is_jump_approaching(&self) -> bool {
        self.runner.active.is_jump_approach()
    }

    pub fn jump_phase(&self) -> Option<JumpPhase> {
        match self.runner.active.payload {
            ActionPayload::Jump(j) => Some(j.phase),
            _ => None,
        }
    }

    pub fn jump_target(&self) -> Option<SurfaceId> {
        match self.runner.active.payload {
            ActionPayload::Jump(j) => Some(j.plan.target),
            _ => None,
        }
    }

    pub fn jump_target_window(&self) -> Option<u64> {
        self.jump_target().and_then(SurfaceId::window_id)
    }

    pub fn clear_recent_surfaces(&mut self) {
        self.recent_surfaces.clear();
    }

    /// 兼容入口：调用 `request_jump_route` 并返回首跳候选。
    pub fn request_jump(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<JumpCandidate, JumpRejectReason> {
        self.request_jump_route(target_window_id, now, ctx)
            .map(|route| route.first())
    }

    /// 供 `sim-jump` 与调试菜单调用：无视 1200ms 稳定门控，规划并启动 1 至 `MAX_JUMP_HOPS` 跳的连续路线。
    /// `target_window_id` 为 `Some(0)` 时跳回 `WorkFloor`，`Some(id)` 跳向指定窗，`None` 优先跳向最近可达窗顶（已在窗顶且无其他窗时跳回地面）。
    pub fn request_jump_route(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<JumpRoute, JumpRejectReason> {
        if self.current.is_physical() {
            return Err(JumpRejectReason::PhysicalActive);
        }
        let cur = try_current_platform(ctx).ok_or(JumpRejectReason::SupportLost)?;
        let cur_foot = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        );
        let q = obstacle::route_query(ctx, cur, cur_foot.x, now, false);
        let mh = ctx.max_jump_hops;
        let route = match target_window_id {
            Some(0) => route_to(q, ctx.terrain.work_floor().id, None, mh),
            Some(wid) => all_routes(q, None, None, mh)
                .into_iter()
                .find(|pr| pr.route.last().target.window_id() == Some(wid))
                .map(|pr| pr.route),
            None => {
                let routes = all_routes(q, None, None, mh);
                if cur.id.is_work_floor() {
                    routes
                        .into_iter()
                        .find(|pr| !pr.route.last().target.is_work_floor())
                        .map(|pr| pr.route)
                } else {
                    let (mut chosen, mut fallback) = (None, None);
                    for pr in routes {
                        let dst = pr.route.last().target;
                        if !dst.is_work_floor() && dst != cur.id {
                            chosen = Some(pr.route);
                            break;
                        }
                        fallback = fallback.or(Some(pr.route));
                    }
                    chosen.or(fallback)
                }
            }
        }
        .ok_or(JumpRejectReason::NoTarget)?;
        if self.begin_jump_route(route.hops(), now, ctx, None, None) {
            Ok(route)
        } else {
            Err(JumpRejectReason::NoArc)
        }
    }

    /// 供调试菜单调用：无视稳定门控，规划并启动连跳到当前可达的最高窗口（已在窗顶时要求严格更高）。
    pub fn request_jump_highest(
        &mut self,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<JumpRoute, JumpRejectReason> {
        if self.current.is_physical() {
            return Err(JumpRejectReason::PhysicalActive);
        }
        let cur = try_current_platform(ctx).ok_or(JumpRejectReason::SupportLost)?;
        let fx = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        )
        .x;
        let q = obstacle::route_query(ctx, cur, fx, now, false);
        let route = all_routes(q, None, None, ctx.max_jump_hops)
            .into_iter()
            .filter(|pr| {
                let last = pr.route.last();
                !last.target.is_work_floor() && (cur.id.is_work_floor() || last.land_y < cur.y)
            })
            .min_by_key(|pr| (pr.route.last().land_y, pr.route.len(), pr.total_dist))
            .map(|pr| pr.route)
            .ok_or_else(|| obstacle::highest_jump_miss_reason(ctx, &cur))?;
        if self.begin_jump_route(route.hops(), now, ctx, None, None) {
            Ok(route)
        } else {
            Err(JumpRejectReason::NoArc)
        }
    }

    /// 供调试面板调用：无视稳定门控按方向规划跳跃（`up == true` 选最近严格更高窗，`false` 选严格更低平台且优先窗顶于地面）。
    pub fn request_jump_direction(
        &mut self,
        up: bool,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<JumpRoute, JumpRejectReason> {
        if self.current.is_physical() {
            return Err(JumpRejectReason::PhysicalActive);
        }
        let cur = try_current_platform(ctx).ok_or(JumpRejectReason::SupportLost)?;
        let fx = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        )
        .x;
        let q = obstacle::route_query(ctx, cur, fx, now, false);
        let routes = all_routes(q, None, None, ctx.max_jump_hops);
        let route = if up {
            routes
                .into_iter()
                .filter(|pr| {
                    let last = pr.route.last();
                    !last.target.is_work_floor() && last.land_y < cur.y
                })
                .min_by_key(|pr| {
                    (
                        cur.y.saturating_sub(pr.route.last().land_y),
                        pr.route.len(),
                        pr.total_dist,
                    )
                })
                .map(|pr| pr.route)
                .ok_or_else(|| obstacle::highest_jump_miss_reason(ctx, &cur))?
        } else {
            routes
                .into_iter()
                .filter(|pr| pr.route.last().land_y > cur.y)
                .min_by_key(|pr| {
                    let last = pr.route.last();
                    (
                        last.target.is_work_floor(),
                        last.land_y.saturating_sub(cur.y),
                        pr.route.len(),
                        pr.total_dist,
                    )
                })
                .map(|pr| pr.route)
                .ok_or(JumpRejectReason::NoTarget)?
        };
        if self.begin_jump_route(route.hops(), now, ctx, None, None) {
            Ok(route)
        } else {
            Err(JumpRejectReason::NoArc)
        }
    }

    pub(super) fn autonomous_jump_candidates(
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

    pub(super) fn pick_and_start_autonomous_jump(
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
    pub(super) fn begin_jump_plan(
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
    pub(super) fn begin_jump_route(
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
