//! 地面行走/追逐的窗口障碍避让、路由查询构造与免打扰模式切换处理。
//! 子模块导航：免打扰与定向行走控制 `control`、路由查询与缓存 `query`。

mod control;
mod query;

use crate::terrain::{
    JumpKind, blocking_windows, enclosing_blocking_window, first_blocking_window, half_win_w,
    outside_jump_candidate_with_envelope,
};

use query::blocker_glance_point;
pub(super) use query::{
    BlockerRouteCache, clamp_floor_chase_x, highest_jump_miss_reason, is_jump_down_landing_clear,
    jump_envelope, route_query,
};

use super::*;

/// 地面走向可跳障碍窗时，距贴边起跳点进入该距离即切入助跑起跳（逻辑像素）。
const JUMP_TRIGGER_DIST_PX: f32 = 220.0;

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
}
