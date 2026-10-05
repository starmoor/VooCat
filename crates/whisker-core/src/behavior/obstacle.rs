//! 地面行走/追逐的窗口障碍避让、跳跃包络取用与免打扰模式切换处理。

use crate::terrain::{
    BODY_HALF_W, JumpEnvelope, JumpKind, JumpRoute, Platform, SURFACE_STABLE_MS, blocking_windows,
    enclosing_blocking_window, first_blocking_window, half_win_w,
    is_jump_down_landing_clear as terrain_jump_down_clear, outside_jump_candidate_with_envelope,
    plan_jump_route_to_with_max_hops, reachable_remapped_jumps, scale_px, win_to_foot,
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
/// 停在不可跳障碍窗边缘时抬头看窗顶的时长（毫秒）。
pub(super) const BLOCKED_GLANCE_MS: u64 = 700;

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

/// 区分“连跳到最高窗”失败原因：确实没有更高窗口 vs 存在更高窗口但超出跳跃范围。
pub(super) fn highest_jump_miss_reason(ctx: &Context, cur: &Platform) -> &'static str {
    let has_higher = ctx
        .terrain
        .platforms()
        .iter()
        .any(|p| !p.id.is_work_floor() && (cur.id.is_work_floor() || p.y < cur.y));
    match (cur.id.is_work_floor(), has_higher) {
        (true, true) => "窗口超出跳跃范围",
        (true, false) => "当前没有可跳的窗口",
        (false, true) => "更高窗口超出跳跃范围",
        (false, false) => "当前已在最高窗口",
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

        if !reachable
            && pass_ignore.is_empty()
            && matches!(purpose, WalkPurpose::Wander | WalkPurpose::Nest)
        {
            match ctx.window_pass_mode {
                WindowPassMode::Block => {}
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
                }
            }
        }

        WalkObstacle::StoppedAtEdge { stop_win_x, glance }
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
        let cur = ctx.terrain.work_floor();
        let route = plan_jump_route_to_with_max_hops(
            ctx.terrain,
            &ctx.perception.windows,
            &cur,
            cur_fx,
            blocker,
            None,
            now,
            true,
            env,
            ctx.max_jump_hops,
        );
        self.route_cache = Some(BlockerRouteCache {
            key,
            cached_at: now,
            valid_until: next_stability_deadline(ctx.terrain, now),
            route: route.clone(),
        });
        route
    }

    /// 设定短暂的被挡抬头注视点（过期后自动失效）。
    pub(super) fn set_blocked_glance(&mut self, point: Point, now: MonoMs) {
        self.blocked_glance = Some((point, MonoMs(now.0.saturating_add(BLOCKED_GLANCE_MS))));
    }

    /// 开启免打扰时中止漫游、追逐、盯光标、打招呼、扑击与跳跃蓄力；保留睡觉、理毛、哈欠、伸懒腰、敲键盘、待机与拖拽/下落/飞行。
    pub fn enter_do_not_disturb(&mut self, now: MonoMs) {
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.blocked_glance = None;
        self.peek_roll = None;
        self.window_pass = None;
        let cancel_active = matches!(
            self.current,
            Behavior::Walk
                | Behavior::ChaseCursor
                | Behavior::ChasePeer
                | Behavior::Watch
                | Behavior::Greet
                | Behavior::Pounce
                | Behavior::Peek
        ) || matches!(
            self.runner.active.payload,
            ActionPayload::Jump(JumpState {
                phase: JumpPhase::Anticipation,
                ..
            })
        );
        if cancel_active {
            self.runner.plan.clear();
            self.runner.pending = None;
            self.enter_idle(now);
        } else {
            self.runner.plan.clear();
        }
    }

    /// 为动作配合眼神模式提供 `(默认屏幕视线方向, 是否允许近距光标吸引)` 提示。
    pub fn action_gaze_hint(&self) -> (Option<(f32, f32)>, bool) {
        let fwd = |lx: f32| geom::local_to_pose_gaze_x(lx, self.facing_left, 0.0);
        match self.current {
            Behavior::Walk => (Some((fwd(0.55), 0.06)), true),
            Behavior::Peek => (Some((fwd(0.65), -0.05)), true),
            Behavior::Stretch => (Some((fwd(0.35), -0.18)), false),
            Behavior::Yawn => (Some((0.0, -0.12)), false),
            Behavior::Drop => (Some((0.0, 0.72)), false),
            Behavior::Held => (Some((0.0, 0.25)), true),
            Behavior::Idle | Behavior::Watch => (None, true),
            Behavior::Jump
            | Behavior::Groom
            | Behavior::Type
            | Behavior::Sleep
            | Behavior::ChaseCursor
            | Behavior::Pounce
            | Behavior::Greet
            | Behavior::ChasePeer
            | Behavior::Nuzzle => (None, false),
        }
    }

    /// 供调试菜单触发：向指定水平方向走一段（走完整 `WalkPurpose::Wander` 避障与免打扰边界逻辑）。
    pub fn request_walk(
        &mut self,
        dir: i8,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<i32, &'static str> {
        if self.current.is_physical() {
            return Err("当前处于物理强制态，稍后再试");
        }
        if ctx.do_not_disturb
            && ctx.dnd_span.is_none()
            && ctx.support.is_none_or(|s| s.is_work_floor())
        {
            return Err("免打扰：被窗口包围，原地不动");
        }
        let s = safe_scale(ctx.scale);
        let (min_x, max_x, ground_y) = grounded_bounds(ctx);
        let dist = scale_px(480.0, s);
        let raw_x = if dir < 0 {
            ctx.window.x.saturating_sub(dist)
        } else {
            ctx.window.x.saturating_add(dist)
        };
        let target_x = raw_x.clamp(min_x, max_x);
        let eps = scale_px(6.0, s).max(1);
        if (target_x - ctx.window.x).abs() <= eps {
            if let Some(jump_x) = self.try_walk_off_window_edge(dir, now, ctx) {
                return Ok(jump_x);
            }
            return Err(if ctx.do_not_disturb {
                "已到免打扰空白区边缘"
            } else {
                "已到当前支撑面边缘"
            });
        }
        self.runner.plan.clear();
        self.runner.pending = None;
        self.enter_step(
            PlanStep::new(
                Behavior::Walk,
                ActionPayload::walk(Point::new(target_x, ground_y), WalkPurpose::Wander),
                StepFail::Abort,
            ),
            now,
            ctx,
        );
        Ok(target_x)
    }

    /// 站在窗顶边缘继续向外走时，沿请求方向发起跳离（优先邻近目标，避开另一侧边缘）。
    fn try_walk_off_window_edge(&mut self, dir: i8, now: MonoMs, ctx: &Context) -> Option<i32> {
        if ctx.do_not_disturb
            || !ctx.window_terrain
            || ctx.support.is_none_or(|id| id.is_work_floor())
        {
            return None;
        }
        let cur = try_current_platform(ctx)?;
        let s = safe_scale(ctx.scale);
        let cur_foot = win_to_foot(Point::new(ctx.window.x, ctx.window.y), &ctx.window, s);
        let edge_x = if dir > 0 { cur.raw_r } else { cur.raw_l };
        let offset = scale_px(BODY_HALF_W + 40.0, s);
        let prefer_x = Some(if dir > 0 {
            edge_x.saturating_add(offset)
        } else {
            edge_x.saturating_sub(offset)
        });
        let edge_tol = i64::from(scale_px(24.0, s));
        let cand = reachable_remapped_jumps(
            ctx.terrain,
            &ctx.perception.windows,
            &cur,
            cur_foot.x,
            prefer_x,
            now,
            false,
            jump_envelope(ctx),
        )
        .into_iter()
        .filter(|c| {
            (c.target != cur.id || c.target_seg != cur.seg)
                && (i64::from(c.takeoff_x) - i64::from(cur_foot.x)).abs() <= edge_tol
                && if dir > 0 {
                    c.land_x > cur.safe_r && c.land_x > cur_foot.x
                } else {
                    c.land_x < cur.safe_l && c.land_x < cur_foot.x
                }
        })
        .min_by_key(|c| {
            (
                (i64::from(c.takeoff_x) - i64::from(cur_foot.x)).abs(),
                (i64::from(c.land_x) - i64::from(c.takeoff_x)).abs(),
                i32::from(c.kind != JumpKind::JumpDown),
            )
        })?;
        self.runner.pending = None;
        if self.begin_jump_plan(cand, cand.land_x, now, ctx, None, None) {
            Some(cand.land_x.saturating_sub(half_win_w(&ctx.window)))
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(crate) fn force_step_for_test(&mut self, step: PlanStep, now: MonoMs, ctx: &Context) {
        self.enter_step(step, now, ctx);
    }
}
