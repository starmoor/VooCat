//! 探头动作的调试面板直触入口：选取附近合法窗口边缘或屏幕左右边缘并排入行走/探头计划。

use crate::terrain::{
    blocking_windows, enclosing_blocking_window, first_blocking_window, half_win_w,
    padded_blocker_x, scale_px,
};

use super::super::super::*;
use super::super::{
    PEEK_DEBUG_RANGE, PEEK_DEBUG_SNAP, plan_peek_for_window, plan_screen_edge_peek,
};

impl BehaviorState {
    /// 供调试面板直触探头：优先找附近合法窗口边缘，无窗时回退至最近的合法屏幕左右边缘。
    pub(in super::super::super) fn debug_trigger_peek(
        &mut self,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<(), &'static str> {
        if !ctx.window_terrain {
            return Err("窗顶地形已关闭，无法探头");
        }
        if self.current == Behavior::Peek {
            return Ok(());
        }
        if ctx.do_not_disturb {
            return Err("免打扰模式下无法探头");
        }
        if ctx.support.is_some_and(|id| !id.is_work_floor()) {
            return Err("只能在地面窗口旁或屏幕边缘探头");
        }
        let s = safe_scale(ctx.scale);
        let hw = half_win_w(&ctx.window);
        let cur_fx = ctx.window.x.saturating_add(hw);
        let max_range = i64::from(scale_px(PEEK_DEBUG_RANGE, s));
        let blockers = blocking_windows(&ctx.perception.windows, ctx.work, ctx.window, s);
        let ignore = enclosing_blocking_window(&blockers, cur_fx, s).map(|b| b.id);

        let mut best: Option<(i64, PeekState)> = None;
        for &b in &blockers {
            let (pl, pr) = padded_blocker_x(b.rect, s);
            let sides: [bool; 2] = if cur_fx <= pl {
                [true, false]
            } else if cur_fx >= pr {
                [false, true]
            } else if (i64::from(cur_fx) - i64::from(pl)).abs()
                <= (i64::from(pr) - i64::from(cur_fx)).abs()
            {
                [true, false]
            } else {
                [false, true]
            };
            for from_left in sides {
                let Some(plan) = plan_peek_for_window(b.rect, b.id, from_left, ctx) else {
                    continue;
                };
                let dist = (i64::from(plan.retreat_win_x) - i64::from(ctx.window.x)).abs();
                if dist > max_range {
                    continue;
                }
                let stop_fx = plan.retreat_win_x.saturating_add(hw);
                if first_blocking_window(&blockers, cur_fx, stop_fx, s, ignore.or(Some(b.id)))
                    .is_some()
                {
                    continue;
                }
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, plan));
                }
            }
        }
        if best.is_none() {
            for left in [true, false] {
                let Some(plan) = plan_screen_edge_peek(left, ctx) else {
                    continue;
                };
                let stop_fx = plan.retreat_win_x.saturating_add(hw);
                if first_blocking_window(&blockers, cur_fx, stop_fx, s, ignore).is_some() {
                    continue;
                }
                let dist = (i64::from(plan.retreat_win_x) - i64::from(ctx.window.x)).abs();
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, plan));
                }
            }
        }
        let Some((dist, plan)) = best else {
            return Err("附近没有合适的窗口或屏幕边缘可探头");
        };
        if dist <= i64::from(scale_px(PEEK_DEBUG_SNAP, s)) {
            if self.begin_peek(plan, now, ctx) {
                Ok(())
            } else {
                Err("窗口或屏幕边缘当前无法探头")
            }
        } else {
            let (_, _, ground_y) = grounded_bounds(ctx);
            self.runner.plan.clear();
            self.runner.pending = None;
            let _ = self.runner.plan.push(PlanStep::new(
                Behavior::Peek,
                ActionPayload::Peek(plan),
                StepFail::Abort,
            ));
            self.enter_step(
                PlanStep::new(
                    Behavior::Walk,
                    ActionPayload::walk(
                        Point::new(plan.retreat_win_x, ground_y),
                        WalkPurpose::PeekApproach,
                    ),
                    StepFail::Abort,
                ),
                now,
                ctx,
            );
            Ok(())
        }
    }
}
