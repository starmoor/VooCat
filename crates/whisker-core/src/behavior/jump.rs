//! 跳跃状态查询、手动/自主跳跃抽样与单跳/多跳路线编排。
//! 子模块导航：自主跳跃抽样与路线编排 `plan`、结构化拒绝原因 `reject`。

mod plan;
mod reject;

pub use self::reject::JumpRejectReason;

use crate::terrain::{
    JumpCandidate, JumpRoute, SurfaceId, plan_jump_route_to_with_max_hops as route_to,
    plan_jump_routes_with_max_hops as all_routes, win_to_foot,
};

use super::{geom::try_current_platform, *};

/// 自主跳跃冷却时长（毫秒）。
pub(super) const JUMP_COOLDOWN_MS: u64 = 18_000;
const RECENT_SURFACE_PENALTY: f64 = 0.2;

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
}
