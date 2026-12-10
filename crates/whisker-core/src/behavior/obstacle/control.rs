//! 地面行为的免打扰中断、调试菜单定向行走与窗缘跳离控制。

use crate::terrain::{
    BODY_HALF_W, JumpKind, half_win_w, reachable_remapped_jumps, scale_px, win_to_foot,
};

use super::super::*;
use super::route_query;

impl BehaviorState {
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
        self.pass_reject = None;
        self.walk_stop_reason = None;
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
        let cand =
            reachable_remapped_jumps(route_query(ctx, cur, cur_foot.x, now, false), prefer_x)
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
