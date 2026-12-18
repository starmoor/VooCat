//! 障碍避让的路由查询构造、多跳规划单槽缓存与地面追逐水平夹紧。

use crate::terrain::{
    JumpEnvelope, JumpRoute, Platform, RouteQuery, SURFACE_STABLE_MS, blocking_windows,
    enclosing_blocking_window, first_blocking_window, half_win_w,
    is_jump_down_landing_clear as terrain_jump_down_clear, plan_jump_route_to_with_max_hops,
    scale_px,
};

use super::*;

const ROUTE_CACHE_BUCKET_PX: i32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockerRouteKey {
    blocker: SurfaceId,
    terrain_rev: u64,
    cur_fx_bucket: i32,
    max_jump_hops: usize,
    env_bits: [u32; 6],
}

/// 地面行走遇不可直跳障碍窗时的单槽多跳规划缓存，避免 60Hz 重复跑 Dijkstra。
#[derive(Debug, Clone)]
pub(in crate::behavior) struct BlockerRouteCache {
    key: BlockerRouteKey,
    cached_at: MonoMs,
    valid_until: Option<MonoMs>,
    route: Option<JumpRoute>,
}

fn env_bits(env: JumpEnvelope) -> [u32; 6] {
    [
        env.up_max_y.to_bits(),
        env.up_max_dx.to_bits(),
        env.hop_min_dx.to_bits(),
        env.hop_max_dx.to_bits(),
        env.down_max_y.to_bits(),
        env.down_max_dx.to_bits(),
    ]
}

fn next_stability_deadline(terrain: &TerrainMap, now: MonoMs) -> Option<MonoMs> {
    terrain
        .platforms()
        .iter()
        .filter(|p| !p.id.is_work_floor())
        .map(|p| MonoMs(p.stable_since.0.saturating_add(SURFACE_STABLE_MS)))
        .filter(|&ready_at| ready_at > now)
        .min()
}

pub(super) fn blocker_glance_point(rect: Rect, from_left: bool, s: f32) -> Point {
    let inset = scale_px(24.0, s);
    let gx = if from_left {
        rect.x.saturating_add(inset).min(rect.right())
    } else {
        rect.right().saturating_sub(inset).max(rect.x)
    };
    Point::new(gx, rect.y)
}

/// 返回当前上下文中生效的跳跃包络。
pub(in crate::behavior) fn jump_envelope(ctx: &Context) -> JumpEnvelope {
    ctx.jump_envelope
}

/// 从行为上下文构造跳跃路由查询。
pub(in crate::behavior) fn route_query<'a>(
    ctx: &'a Context,
    cur: Platform,
    cur_foot_x: i32,
    now: MonoMs,
    require_stable: bool,
) -> RouteQuery<'a> {
    RouteQuery {
        terrain: ctx.terrain,
        windows: &ctx.perception.windows,
        cur,
        cur_foot_x,
        now,
        require_stable,
        env: jump_envelope(ctx),
    }
}

/// 区分“连跳到最高窗”失败原因：确实没有更高窗口 vs 存在更高窗口但超出跳跃范围。
pub(in crate::behavior) fn highest_jump_miss_reason(
    ctx: &Context,
    cur: &Platform,
) -> JumpRejectReason {
    let has_higher = ctx
        .terrain
        .platforms()
        .iter()
        .any(|p| !p.id.is_work_floor() && (cur.id.is_work_floor() || p.y < cur.y));
    match (cur.id.is_work_floor(), has_higher) {
        (true, true) => JumpRejectReason::EnvelopeOut,
        (true, false) => JumpRejectReason::NoWindow,
        (false, true) => JumpRejectReason::HigherEnvelopeOut,
        (false, false) => JumpRejectReason::AlreadyHighest,
    }
}

/// 检查从 `cur` 跳下到 `dst` 的 `foot_x` 是否避开起跳窗与更低高度的障碍窗内部。
pub(in crate::behavior) fn is_jump_down_landing_clear(
    cur: &Platform,
    dst: &Platform,
    foot_x: i32,
    ctx: &Context,
) -> bool {
    terrain_jump_down_clear(ctx.terrain, &ctx.perception.windows, cur, dst, foot_x)
}

/// 地面追逐（鼠标/同伴）按障碍窗夹紧水平目标，返回 `(夹紧后窗口x, 被挡时抬头注视点)`。
pub(in crate::behavior) fn clamp_floor_chase_x(
    here_win_x: i32,
    desired_win_x: i32,
    ctx: &Context,
) -> (i32, Option<Point>) {
    if !ctx.window_terrain || ctx.support.is_some_and(|s| !s.is_work_floor()) {
        return (desired_win_x, None);
    }
    let s = safe_scale(ctx.scale);
    let hw = half_win_w(&ctx.window);
    let cur_fx = here_win_x.saturating_add(hw);
    let want_fx = desired_win_x.saturating_add(hw);
    let blockers = blocking_windows(&ctx.perception.windows, ctx.work, ctx.window, s);
    let ignore = enclosing_blocking_window(&blockers, cur_fx, s).map(|b| b.id);
    if let Some((b, stop_fx)) = first_blocking_window(&blockers, cur_fx, want_fx, s, ignore) {
        let (min_x, max_x, _) = grounded_bounds(ctx);
        let stop_wx = stop_fx.saturating_sub(hw).clamp(min_x, max_x);
        let glance = blocker_glance_point(b.rect, want_fx > cur_fx, s);
        (stop_wx, Some(glance))
    } else {
        (desired_win_x, None)
    }
}

impl BehaviorState {
    pub(super) fn cached_blocker_route(
        &mut self,
        blocker: SurfaceId,
        cur_fx: i32,
        now: MonoMs,
        env: JumpEnvelope,
        ctx: &Context,
    ) -> Option<JumpRoute> {
        let key = BlockerRouteKey {
            blocker,
            terrain_rev: ctx.terrain.revision(),
            cur_fx_bucket: cur_fx.div_euclid(ROUTE_CACHE_BUCKET_PX),
            max_jump_hops: ctx.max_jump_hops,
            env_bits: env_bits(env),
        };
        if let Some(cache) = self.route_cache.as_ref()
            && cache.key == key
            && now >= cache.cached_at
            && cache.valid_until.is_none_or(|u| now < u)
        {
            return cache.route.clone();
        }
        let q = route_query(ctx, ctx.terrain.work_floor(), cur_fx, now, true);
        let route = plan_jump_route_to_with_max_hops(q, blocker, None, ctx.max_jump_hops);
        self.route_cache = Some(BlockerRouteCache {
            key,
            cached_at: now,
            valid_until: next_stability_deadline(ctx.terrain, now),
            route: route.clone(),
        });
        route
    }
}
