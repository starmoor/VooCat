//! 跳跃状态查询、手动/自主跳跃抽样与单跳/多跳路线编排。
//! 子模块导航：自主跳跃抽样与路线编排 `plan`。

mod plan;

use std::fmt;

use crate::terrain::{
    JumpCandidate, JumpRoute, SurfaceId, plan_jump_route_to_with_max_hops as route_to,
    plan_jump_routes_with_max_hops as all_routes, win_to_foot,
};

use super::{geom::try_current_platform, *};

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
}
