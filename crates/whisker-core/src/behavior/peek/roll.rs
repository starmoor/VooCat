//! 探头动作的自主概率抽样：靠近障碍窗或屏幕左右边缘时决定是否触发探头。

use crate::terrain::scale_px;

use super::super::*;
use super::{plan_peek_for_window, plan_screen_edge_peek};

/// 遇到可跳障碍窗时触发探头的百分比概率（`0..=100`）。
const PEEK_CHANCE_REACHABLE: u64 = 35;
/// 遇到不可跳障碍窗时触发探头的百分比概率（`0..=100`）。
const PEEK_CHANCE_BLOCKED: u64 = 50;
/// 自主漫步贴近屏幕左右边缘时触发探头的百分比概率（`0..=100`）。
const PEEK_CHANCE_SCREEN_EDGE: u64 = 30;
/// 判定当前窗口已贴近屏幕左右边缘的容差（逻辑像素）。
const PEEK_SCREEN_EDGE_TOL: f32 = 8.0;

impl BehaviorState {
    /// 在地面自由漫步靠近同一障碍窗时只掷一次探头概率，命中且几何合法时返回计划。
    pub(in super::super) fn try_roll_peek_at_blocker(
        &mut self,
        blocker: crate::terrain::BlockingWindow,
        from_left: bool,
        reachable: bool,
        now: MonoMs,
        ctx: &Context,
    ) -> Option<PeekState> {
        if self.stationary_activity_lock || self.ambient_policy(ctx) == AmbientPolicy::Quiet {
            return None;
        }
        let plan = plan_peek_for_window(blocker.rect, blocker.id, from_left, ctx)?;
        let decided = match self.peek_roll {
            Some((id, yes)) if id == blocker.id => yes,
            _ => {
                let ready = self.runner.cooldowns.is_action_ready(Behavior::Peek, now);
                let yes = if ready {
                    let chance = if reachable {
                        PEEK_CHANCE_REACHABLE
                    } else {
                        PEEK_CHANCE_BLOCKED
                    };
                    (self.next_rand() % 100) < chance
                } else {
                    false
                };
                self.peek_roll = Some((blocker.id, yes));
                yes
            }
        };
        decided.then_some(plan)
    }

    /// 地面自由漫步到达屏幕左右边缘时按概率触发一次屏幕边缘探头。
    pub(in super::super) fn try_roll_screen_edge_peek(
        &mut self,
        now: MonoMs,
        ctx: &Context,
    ) -> Option<PeekState> {
        if self.stationary_activity_lock
            || self.ambient_policy(ctx) == AmbientPolicy::Quiet
            || !self.runner.cooldowns.is_action_ready(Behavior::Peek, now)
        {
            return None;
        }
        let (min_x, max_x, _) = grounded_bounds(ctx);
        let tol = i64::from(scale_px(PEEK_SCREEN_EDGE_TOL, safe_scale(ctx.scale)));
        let left = if (i64::from(ctx.window.x) - i64::from(min_x)).abs() <= tol {
            true
        } else if (i64::from(ctx.window.x) - i64::from(max_x)).abs() <= tol {
            false
        } else {
            return None;
        };
        let plan = plan_screen_edge_peek(left, ctx)?;
        ((self.next_rand() % 100) < PEEK_CHANCE_SCREEN_EDGE).then_some(plan)
    }
}
