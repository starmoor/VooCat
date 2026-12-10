//! 地面行走/追逐的窗口障碍避让、路由查询构造与免打扰模式切换处理。
//! 子模块导航：免打扰与定向行走控制 `control`。

mod control;

use crate::terrain::{
    JumpEnvelope, JumpKind, JumpRoute, Platform, RouteQuery, SURFACE_STABLE_MS, blocking_windows,
    enclosing_blocking_window, first_blocking_window, half_win_w,
    is_jump_down_landing_clear as terrain_jump_down_clear, outside_jump_candidate_with_envelope,
    plan_jump_route_to_with_max_hops, scale_px,
};

use super::*;

/// 地面走向可跳障碍窗时，距贴边起跳点进入该距离即切入助跑起跳（逻辑像素）。
const JUMP_TRIGGER_DIST_PX: f32 = 220.0;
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
pub(super) struct BlockerRouteCache {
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
/// 地面 `Walk` 的单拍障碍检测结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WalkObstacle {
    Clear,
    JumpStarted,
    PeekStarted,
    PassStarted {
        exit_win_x: Option<i32>,
        from_left: bool,
    },
    ApproachEdge {
        stop_win_x: i32,
    },
    StoppedAtEdge {
        stop_win_x: i32,
        glance: Point,
        reason: &'static str,
    },
}

fn blocker_glance_point(rect: Rect, from_left: bool, s: f32) -> Point {
    let inset = scale_px(24.0, s);
    let gx = if from_left {
        rect.x.saturating_add(inset).min(rect.right())
    } else {
        rect.right().saturating_sub(inset).max(rect.x)
    };
    Point::new(gx, rect.y)
}

/// 返回当前上下文中生效的跳跃包络。
pub(super) fn jump_envelope(ctx: &Context) -> JumpEnvelope {
    ctx.jump_envelope
}

/// 从行为上下文构造跳跃路由查询。
pub(super) fn route_query<'a>(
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
pub(super) fn highest_jump_miss_reason(ctx: &Context, cur: &Platform) -> JumpRejectReason {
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
pub(super) fn is_jump_down_landing_clear(
    cur: &Platform,
    dst: &Platform,
    foot_x: i32,
    ctx: &Context,
) -> bool {
    terrain_jump_down_clear(ctx.terrain, &ctx.perception.windows, cur, dst, foot_x)
}

/// 地面追逐（鼠标/同伴）按障碍窗夹紧水平目标，返回 `(夹紧后窗口x, 被挡时抬头注视点)`。
pub(super) fn clamp_floor_chase_x(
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
    /// 地面 `Walk` 的障碍避让：靠近可跳窗时从窗外起跳，不可跳时夹紧在边缘并抬头看窗顶。
    pub(super) fn resolve_floor_walk_obstacle(
        &mut self,
        target_win_x: i32,
        purpose: WalkPurpose,
        pass_ignore: &[SurfaceId],
        now: MonoMs,
        ctx: &Context,
    ) -> WalkObstacle {
        if !ctx.window_terrain
            || ctx.do_not_disturb
            || ctx.support.is_some_and(|s| !s.is_work_floor())
        {
            return WalkObstacle::Clear;
        }
        let s = safe_scale(ctx.scale);
        let hw = half_win_w(&ctx.window);
        let cur_fx = ctx.window.x.saturating_add(hw);
        let target_fx = target_win_x.saturating_add(hw);
        let blockers = blocking_windows(&ctx.perception.windows, ctx.work, ctx.window, s);
        if blockers.is_empty() {
            return WalkObstacle::Clear;
        }

        let env = jump_envelope(ctx);
        let mut ignore = None;
        if let Some(enc) = enclosing_blocking_window(&blockers, cur_fx, s) {
            if !pass_ignore.contains(&enc.id)
                && purpose == WalkPurpose::Wander
                && ctx.window_terrain
                && !self.recent_surfaces.visited_recently(enc.id, now)
            {
                let cur = ctx.terrain.work_floor();
                if let Some(cand) = ctx
                    .terrain
                    .reachable_jumps_with_envelope(&cur, cur_fx, now, true, Some(target_fx), env)
                    .into_iter()
                    .find(|c| c.target == enc.id && c.kind == JumpKind::JumpUp)
                    && self.begin_jump_plan(cand, cand.land_x, now, ctx, None, None)
                {
                    return WalkObstacle::JumpStarted;
                }
            }
            // 已被该窗包裹且暂不可跳上时放行走出，避免永久卡死（仍受其他障碍窗约束）。
            ignore = Some(enc.id);
        }

        let next_blocker = if pass_ignore.is_empty() {
            first_blocking_window(&blockers, cur_fx, target_fx, s, ignore)
        } else {
            let filtered: Vec<_> = blockers
                .iter()
                .copied()
                .filter(|b| !pass_ignore.contains(&b.id) && ignore != Some(b.id))
                .collect();
            first_blocking_window(&filtered, cur_fx, target_fx, s, None)
        };
        let Some((blocker, stop_fx)) = next_blocker else {
            return WalkObstacle::Clear;
        };
        let (min_x, max_x, _) = grounded_bounds(ctx);
        let stop_win_x = stop_fx.saturating_sub(hw).clamp(min_x, max_x);
        // 用移动方向而非 `cur_fx <= stop_fx`，避免贴在窗右缘（`cur_fx == pad_r`）向左走时误判为从左接近。
        let from_left = target_fx > cur_fx;
        let glance = blocker_glance_point(blocker.rect, from_left, s);
        let direct_cand = (purpose == WalkPurpose::Wander && ctx.window_terrain)
            .then(|| {
                outside_jump_candidate_with_envelope(
                    ctx.terrain,
                    &blockers,
                    blocker,
                    cur_fx,
                    now,
                    true,
                    env,
                )
            })
            .flatten();
        let route = (purpose == WalkPurpose::Wander && ctx.window_terrain && direct_cand.is_none())
            .then(|| self.cached_blocker_route(blocker.id, cur_fx, now, env, ctx))
            .flatten();
        let reachable = direct_cand.is_some() || route.is_some();
        let dist_to_edge = (i64::from(stop_win_x) - i64::from(ctx.window.x)).abs();
        let allow_peek_roll = ctx.window_pass_mode == WindowPassMode::Block || reachable;
        if purpose == WalkPurpose::Wander
            && allow_peek_roll
            && dist_to_edge as f32 <= JUMP_TRIGGER_DIST_PX * s
            && let Some(plan) =
                self.try_roll_peek_at_blocker(blocker, from_left, reachable, now, ctx)
        {
            let thresh = (6.0 * s).round().max(1.0) as i64;
            if dist_to_edge <= thresh && self.begin_peek(plan, now, ctx) {
                return WalkObstacle::PeekStarted;
            }
            return WalkObstacle::ApproachEdge { stop_win_x };
        }

        if let Some(cand) = direct_cand {
            let dist = (i64::from(cand.takeoff_x) - i64::from(cur_fx)).abs() as f32;
            if dist <= JUMP_TRIGGER_DIST_PX * s
                && self.begin_jump_plan(cand, cand.land_x, now, ctx, None, None)
            {
                return WalkObstacle::JumpStarted;
            }
            return WalkObstacle::ApproachEdge { stop_win_x };
        }
        if let Some(route) = route {
            let first = route.first();
            let dist = (i64::from(first.takeoff_x) - i64::from(cur_fx)).abs() as f32;
            if dist <= JUMP_TRIGGER_DIST_PX * s
                && self.begin_jump_route(route.hops(), now, ctx, None, None)
            {
                return WalkObstacle::JumpStarted;
            }
            let ahead =
                (from_left && first.takeoff_x > cur_fx) || (!from_left && first.takeoff_x < cur_fx);
            if ahead {
                return WalkObstacle::ApproachEdge { stop_win_x };
            }
        }

        let mut reason = if from_left {
            "右侧窗口阻挡，已停在窗缘"
        } else {
            "左侧窗口阻挡，已停在窗缘"
        };
        if !reachable
            && pass_ignore.is_empty()
            && matches!(purpose, WalkPurpose::Wander | WalkPurpose::Nest)
        {
            match ctx.window_pass_mode {
                WindowPassMode::Block => {
                    reason = if from_left {
                        "右侧窗口阻挡（当前穿行模式为「挡住」，可切「窗后阴影」或「窗前过」）"
                    } else {
                        "左侧窗口阻挡（当前穿行模式为「挡住」，可切「窗后阴影」或「窗前过」）"
                    };
                }
                WindowPassMode::Front => return WalkObstacle::Clear,
                WindowPassMode::BehindHide | WindowPassMode::BehindShadow => {
                    let trigger = (pass::PASS_TRIGGER_DIST_PX * s).round().max(1.0) as i64;
                    if dist_to_edge > trigger {
                        return WalkObstacle::ApproachEdge { stop_win_x };
                    }
                    let arrive_thresh = (6.0 * s).round().max(1.0) as i64;
                    let report_reject = dist_to_edge <= arrive_thresh;
                    if let Some(exit_win_x) = self.try_begin_window_pass(
                        blocker,
                        from_left,
                        &blockers,
                        report_reject,
                        ctx,
                    ) {
                        return WalkObstacle::PassStarted {
                            exit_win_x,
                            from_left,
                        };
                    }
                    reason = if self.pass_reject.is_some() {
                        "前方窗口窗后无落脚出口，已停在窗缘"
                    } else {
                        "前方窗口暂不满足穿行条件（高度或边缘受限），已停在窗缘"
                    };
                }
            }
        } else if reachable {
            reason = "前方窗口可跳但当前位置不满足起跳方向，已停在窗缘";
        } else if !pass_ignore.is_empty() {
            reason = "前方仍有相邻窗口阻挡，已停在窗缘";
        }

        WalkObstacle::StoppedAtEdge {
            stop_win_x,
            glance,
            reason,
        }
    }

    fn cached_blocker_route(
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
