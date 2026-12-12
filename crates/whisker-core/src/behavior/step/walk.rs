//! 行为状态机中 `Walk` 动作的单拍避障、穿行与步进推进。

use super::super::*;

impl BehaviorState {
    pub(super) fn tick_walk(
        &mut self,
        now: MonoMs,
        dt: f32,
        here: Point,
        scale: f32,
        ctx: &Context,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        let none = TickOutput::default();
        let ActionPayload::Walk {
            target: raw_to,
            purpose,
            ..
        } = self.runner.active.payload
        else {
            return (none, StepOutcome::Failed);
        };
        if ctx.do_not_disturb
            && ctx.dnd_span.is_none()
            && ctx.support.is_none_or(|s| s.is_work_floor())
        {
            return (none, StepOutcome::Done);
        }
        // 宽限期内支撑面缺失时原地冻结且保留原目标，避免误判 arrived 或朝丢失窗顶继续迈步。
        if super::super::geom::try_current_platform(ctx).is_none() {
            return (none, StepOutcome::Continue);
        }
        let (min_x, max_x, ground_y) = grounded_bounds(ctx);
        let mut to = Point::new(raw_to.x.clamp(min_x, max_x), ground_y);
        let mut blocked_glance = None;
        let mut blocked_reason = None;
        let mut inside_pass = false;
        if purpose != WalkPurpose::JumpApproach {
            let pass_status = self.update_active_window_pass(ctx, to.x);
            inside_pass = pass_status.inside;
            if let Some(exit_x) = pass_status.exit_win_x {
                let ext = pass::extend_x_for_pass(to.x, exit_x, pass_status.from_left)
                    .clamp(min_x, max_x);
                if ext != to.x {
                    to.x = ext;
                    if let ActionPayload::Walk { ref mut target, .. } = self.runner.active.payload {
                        target.x = ext;
                    }
                }
                self.extend_walk_deadline(here, to, now, scale);
            }
            match self.resolve_floor_walk_obstacle(to.x, purpose, &pass_status.ignore, now, ctx) {
                obstacle::WalkObstacle::Clear => {}
                obstacle::WalkObstacle::JumpStarted | obstacle::WalkObstacle::PeekStarted => {
                    return (none, StepOutcome::Continue);
                }
                obstacle::WalkObstacle::PassStarted {
                    exit_win_x: Some(exit_win_x),
                    from_left,
                } => {
                    let ext =
                        pass::extend_x_for_pass(to.x, exit_win_x, from_left).clamp(min_x, max_x);
                    to.x = ext;
                    if let ActionPayload::Walk { ref mut target, .. } = self.runner.active.payload {
                        target.x = ext;
                    }
                    self.extend_walk_deadline(here, to, now, scale);
                }
                obstacle::WalkObstacle::PassStarted {
                    exit_win_x: None, ..
                } => {}
                obstacle::WalkObstacle::ApproachEdge { stop_win_x } => {
                    to.x = stop_win_x;
                }
                obstacle::WalkObstacle::StoppedAtEdge {
                    stop_win_x,
                    glance,
                    reason,
                } => {
                    to.x = stop_win_x;
                    blocked_glance = Some(glance);
                    blocked_reason = Some(reason);
                }
            }
        }
        let to_nest = purpose == WalkPurpose::Nest;
        // 跳跃助跑、探头接近与窗后穿行要求精确停在落点/窗缘，避免提前结束或差出 1..6px。
        let thresh = if matches!(
            purpose,
            WalkPurpose::JumpApproach | WalkPurpose::PeekApproach
        ) || self.window_pass.is_some()
        {
            0
        } else {
            (6.0 * scale).round().max(1.0) as i64
        };
        let arrived = (i64::from(to.x) - i64::from(here.x)).abs() <= thresh
            && (i64::from(to.y) - i64::from(here.y)).abs() <= thresh;
        if arrived && (!just_entered || blocked_glance.is_some()) {
            if let Some(glance) = blocked_glance {
                self.facing_left = glance.x < here.x.saturating_add(ctx.window.w / 2);
                self.set_blocked_glance(glance, now);
                if !to_nest && self.pass_reject.is_none() {
                    self.walk_stop_reason = blocked_reason;
                }
                if to_nest {
                    self.runner.plan.clear();
                    return (
                        none,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Sleep,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    );
                }
            } else if purpose == WalkPurpose::Wander
                && self.window_pass.is_none()
                && let Some(plan) = self.try_roll_screen_edge_peek(now, ctx)
                && self.begin_peek(plan, now, ctx)
            {
                return (none, StepOutcome::Continue);
            }
            return (none, StepOutcome::Done);
        }
        let walk_expired = self.runner.active.is_expired(now);
        if !just_entered && walk_expired && (!to_nest || self.runner.active.phase >= 180.0 * 9.0) {
            if !to_nest {
                self.walk_stop_reason = Some("行走超时中止，已停在当前位置");
            }
            return (none, StepOutcome::Failed);
        }
        // 纯竖直的一步没有左右可言，保持原来的朝向。
        if to.x != here.x {
            self.facing_left = to.x < here.x;
        } else if let Some(glance) = blocked_glance {
            self.facing_left = glance.x < here.x.saturating_add(ctx.window.w / 2);
        }
        let speed_mult = if inside_pass {
            pass::PASS_SPEED_MULT
        } else {
            1.0
        };
        self.runner.active.phase += dt * 9.0 * speed_mult;
        let (new, _) = if let ActionPayload::Walk { ref mut rem, .. } = self.runner.active.payload {
            step_toward_accum(here, to, WALK_SPEED * speed_mult * scale * dt, rem)
        } else {
            return (none, StepOutcome::Failed);
        };
        (
            TickOutput {
                move_to: Some(new),
                landed: None,
            },
            StepOutcome::Continue,
        )
    }
}
