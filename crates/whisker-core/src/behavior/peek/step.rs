//! 探头动作的调试直触、三段式滑入/停留/退回推进与写生姿态合成。
//! 子模块导航：调试面板直触入口见 `step/debug_trigger.rs`。

mod debug_trigger;

use crate::terrain::{half_win_w, padded_blocker_x, scale_px};

use super::super::{state::PeekAnchor, *};
use super::{
    PEEK_CUT_X, PEEK_EDGE_FOLLOW_TOL, PEEK_RETREAT_MS, find_live_window, peek_hold_weight,
    plan_peek_for_window, plan_screen_edge_peek,
};

impl BehaviorState {
    /// 推进探头动作：跟踪窗口或屏幕边缘并在滑入/停留/退回间平滑过渡。
    pub(in super::super) fn tick_peek(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        policy: AmbientPolicy,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        let ActionPayload::Peek(mut p) = self.runner.active.payload else {
            return (TickOutput::default(), StepOutcome::Failed);
        };
        if policy == AmbientPolicy::Quiet
            && p.elapsed_ms < p.duration_ms.saturating_sub(PEEK_RETREAT_MS)
        {
            p.duration_ms = p.elapsed_ms.saturating_add(PEEK_RETREAT_MS);
        }
        let s = safe_scale(ctx.scale);
        let (_, _, ground_y) = grounded_bounds(ctx);
        let hw = half_win_w(&ctx.window);
        let cur_fx = ctx.window.x.saturating_add(hw);
        let tol = i64::from(scale_px(PEEK_EDGE_FOLLOW_TOL, s));

        match p.anchor {
            PeekAnchor::Window(window) => {
                let Some(live) = find_live_window(ctx, window) else {
                    return (TickOutput::default(), StepOutcome::Done);
                };
                let new_edge = if p.from_left {
                    live.rect.x
                } else {
                    live.rect.right()
                };
                let shifted = (i64::from(new_edge) - i64::from(p.edge_x)).abs() > tol;
                match plan_peek_for_window(live.rect, window, p.from_left, ctx) {
                    Some(updated) if !shifted => {
                        p.edge_x = updated.edge_x;
                        p.retreat_win_x = updated.retreat_win_x;
                        p.peek_win_x = updated.peek_win_x;
                    }
                    _ => {
                        let (pl, pr) = padded_blocker_x(live.rect, s);
                        let move_to = if cur_fx > pl && cur_fx < pr {
                            let (min_x, max_x, _) = grounded_bounds(ctx);
                            let left_wx = pl.saturating_sub(hw);
                            let right_wx = pr.saturating_sub(hw);
                            let escape_x = match (
                                left_wx >= min_x && left_wx <= max_x,
                                right_wx >= min_x && right_wx <= max_x,
                            ) {
                                (true, true) => {
                                    if (i64::from(ctx.window.x) - i64::from(left_wx)).abs()
                                        <= (i64::from(ctx.window.x) - i64::from(right_wx)).abs()
                                    {
                                        left_wx
                                    } else {
                                        right_wx
                                    }
                                }
                                (true, false) => left_wx,
                                (false, true) => right_wx,
                                (false, false) => p.retreat_win_x.clamp(min_x, max_x),
                            };
                            (escape_x != ctx.window.x).then_some(Point::new(escape_x, ground_y))
                        } else {
                            None
                        };
                        return (
                            TickOutput {
                                move_to,
                                landed: None,
                            },
                            StepOutcome::Done,
                        );
                    }
                }
            }
            PeekAnchor::ScreenEdge { left } => match plan_screen_edge_peek(left, ctx) {
                Some(updated)
                    if (i64::from(updated.retreat_win_x) - i64::from(p.retreat_win_x)).abs()
                        <= tol =>
                {
                    p.edge_x = updated.edge_x;
                    p.retreat_win_x = updated.retreat_win_x;
                    p.peek_win_x = updated.peek_win_x;
                }
                _ => return (TickOutput::default(), StepOutcome::Done),
            },
        }

        if !just_entered {
            p.elapsed_ms = p.elapsed_ms.saturating_add(dt_clamped);
        }
        let hold_w = peek_hold_weight(p.elapsed_ms, p.duration_ms);
        let x = (p.retreat_win_x as f32 + (p.peek_win_x - p.retreat_win_x) as f32 * hold_w).round()
            as i32;
        let target = Point::new(x, ground_y);
        self.facing_left = p.from_left;
        if p.elapsed_ms >= p.duration_ms {
            self.runner
                .cooldowns
                .mark_action_completed(Behavior::Peek, now);
            let final_pt = Point::new(p.retreat_win_x, ground_y);
            return (
                TickOutput {
                    move_to: (final_pt != Point::new(ctx.window.x, ctx.window.y))
                        .then_some(final_pt),
                    landed: None,
                },
                StepOutcome::Done,
            );
        }
        self.runner.active.payload = ActionPayload::Peek(p);
        (
            TickOutput {
                move_to: (target != Point::new(ctx.window.x, ctx.window.y)).then_some(target),
                landed: None,
            },
            StepOutcome::Continue,
        )
    }

    /// 探头姿态：身子与四肢收在窗后或屏幕外侧，脑袋前探并轻歪好奇张望，尾巴压低避免露在矮窗上方。
    pub(in super::super) fn apply_peek_pose(&self, t: f32, pose: &mut Pose) {
        let (hold_w, is_screen_edge) = match self.runner.active.payload {
            ActionPayload::Peek(p) => (
                peek_hold_weight(p.elapsed_ms, p.duration_ms),
                matches!(p.anchor, PeekAnchor::ScreenEdge { .. }),
            ),
            _ => (1.0, false),
        };
        pose.mode = BodyMode::Stand;
        pose.emotion = Emotion::Curious;
        pose.body_dx = if is_screen_edge {
            -PEEK_CUT_X * hold_w
        } else {
            0.0
        };
        pose.body_dy = 0.5 * hold_w;
        pose.body_tilt = 2.0 * hold_w;
        pose.spine_arch = 0.04;
        pose.leg_dx = [-6.0 * hold_w; 4];
        pose.head_dx = 10.0 * hold_w;
        pose.head_dy = -hold_w;
        pose.head_tilt = (t * 1.9).sin() * 7.5 * hold_w;
        pose.ear_l = -8.0 * hold_w;
        pose.ear_r = 10.0 * hold_w;
        pose.tail_lift = -12.0;
        pose.tail_wag = (t * 2.0).sin() * 6.0;
        pose.eye_open = 1.0;
        pose.pupil_scale = 1.18;
    }
}

#[cfg(test)]
impl BehaviorState {
    pub(crate) fn set_peek_cooldown_for_test(&mut self, now: MonoMs, ms: u64) {
        self.runner
            .cooldowns
            .set_action_cooldown(Behavior::Peek, now, ms);
    }
}
