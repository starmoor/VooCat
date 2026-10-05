//! 跳跃起跳校验与蓄力、飞行、落地三阶段状态推进。

use crate::terrain::{
    JumpKind, Platform, classify_jump_with_envelope, foot_off_y, foot_to_win, is_contiguous,
    scale_px, win_to_foot,
};

use super::{
    geom::{landing_impact, try_current_platform},
    *,
};

const JUMP_ANTICIPATION_MIN_MS: u64 = 160;
const JUMP_ANTICIPATION_EXTRA_MS: u64 = 61;
const JUMP_LANDING_MIN_MS: u64 = 180;
const JUMP_LANDING_EXTRA_MS: u64 = 61;
const JUMP_SNAP_TOL_PX: f32 = 24.0;
const JUMP_ABORT_TOL_PX: f32 = 120.0;

fn target_delta(p: Platform, land_foot: Point) -> (i64, i64) {
    let cx = p.clamp_x(land_foot.x);
    (
        (i64::from(cx) - i64::from(land_foot.x)).abs(),
        (i64::from(p.y) - i64::from(land_foot.y)).abs(),
    )
}

/// 校验起跳面未变且未失效、目标仍在贴合容差内、实际起落点满足 1-hop 包络且抛物线有解。
pub(super) fn validate_jump_launch(
    ctx: &Context,
    state: &JumpState,
) -> Option<(Platform, Point, Point, JumpArc)> {
    let cur = try_current_platform(ctx)?;
    if cur.id != state.takeoff_surface {
        return None;
    }
    let s = safe_scale(ctx.scale);
    let snap_tol = i64::from(scale_px(JUMP_SNAP_TOL_PX, s));
    let dst = ctx
        .terrain
        .find_platform(state.plan.target, state.plan.land_foot.x)?;
    let (dx, dy) = target_delta(dst, state.plan.land_foot);
    if dx > snap_tol || dy > snap_tol {
        return None;
    }
    let cur_foot = win_to_foot(Point::new(ctx.window.x, ctx.window.y), &ctx.window, s);
    let land_foot = Point::new(dst.clamp_x(state.plan.land_foot.x), dst.y);
    let same_surface = dst.id == cur.id;
    let contiguous = is_contiguous(cur, dst);
    let dx_log = (i64::from(land_foot.x) - i64::from(cur_foot.x)).abs() as f64 / f64::from(s);
    let up_log = (i64::from(cur_foot.y) - i64::from(land_foot.y)) as f64 / f64::from(s);
    let env = obstacle::jump_envelope(ctx);
    let kind = classify_jump_with_envelope(dx_log, up_log, same_surface, contiguous, env)?;
    if kind == JumpKind::JumpDown
        && !obstacle::is_jump_down_landing_clear(&cur, &dst, land_foot.x, ctx)
    {
        return None;
    }
    let arc = solve_parabola(cur_foot, land_foot, ctx.work.y, s)?;
    Some((dst, cur_foot, land_foot, arc))
}

fn apex_window_y(arc: JumpArc, scale: f32) -> i32 {
    (arc.apex_y - f64::from(foot_off_y(scale)))
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

fn abort_to_drop(
    vx: f32,
    vy: f32,
    max_speed: f32,
    start_y: i32,
    move_to: Option<Point>,
) -> (TickOutput, StepOutcome) {
    let clamp_v = |v: f32| {
        if v.is_finite() {
            v.clamp(-max_speed, max_speed)
        } else {
            0.0
        }
    };
    let step = PlanStep::new(
        Behavior::Drop,
        ActionPayload::Drop {
            vx: clamp_v(vx),
            vy: clamp_v(vy),
            start_y,
            from_struggle: false,
            landing_ms: None,
            impact: 0.0,
        },
        StepFail::Abort,
    );
    (
        TickOutput {
            move_to,
            landed: None,
        },
        StepOutcome::Transition(step),
    )
}

impl BehaviorState {
    pub(super) fn prepare_jump_state(&mut self, state: &mut JumpState, ctx: &Context) -> bool {
        let Some((dst, cur_foot, land_foot, arc)) = validate_jump_launch(ctx, state) else {
            return false;
        };
        if land_foot.x != cur_foot.x {
            self.facing_left = land_foot.x < cur_foot.x;
        }
        state.plan.land_foot = land_foot;
        state.plan.target_seg = dst.seg;
        state.phase = JumpPhase::Anticipation;
        state.phase_ms = 0;
        state.phase_dur_ms =
            JUMP_ANTICIPATION_MIN_MS + self.next_rand() % JUMP_ANTICIPATION_EXTRA_MS;
        state.arc = Some(arc);
        true
    }

    pub(super) fn tick_jump(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        let ActionPayload::Jump(j) = self.runner.active.payload.clone() else {
            return (TickOutput::default(), StepOutcome::Failed);
        };
        match j.phase {
            JumpPhase::Anticipation => {
                self.tick_jump_anticipation(j, dt_clamped, ctx, just_entered)
            }
            JumpPhase::Flight => self.tick_jump_flight(j, now, dt_clamped, ctx, just_entered),
            JumpPhase::Landing => self.tick_jump_landing(j, now, dt_clamped, just_entered),
        }
    }

    fn tick_jump_anticipation(
        &mut self,
        mut j: JumpState,
        dt_clamped: u64,
        ctx: &Context,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        let none = TickOutput::default();
        let Some((dst, cur_foot, latest_land, arc)) = validate_jump_launch(ctx, &j) else {
            return (none, StepOutcome::Failed);
        };
        if j.plan.land_foot.x != cur_foot.x {
            self.facing_left = j.plan.land_foot.x < cur_foot.x;
        }
        if !just_entered {
            j.phase_ms = j.phase_ms.saturating_add(dt_clamped);
        }
        if j.phase_ms >= j.phase_dur_ms {
            if latest_land.x != cur_foot.x {
                self.facing_left = latest_land.x < cur_foot.x;
            }
            j.plan.land_foot = latest_land;
            j.plan.target_seg = dst.seg;
            j.arc = Some(arc);
            j.phase = JumpPhase::Flight;
            j.phase_ms = 0;
            j.phase_dur_ms = (arc.duration * 1000.0).round().max(1.0) as u64;
        }
        self.runner.active.payload = ActionPayload::Jump(j);
        (none, StepOutcome::Continue)
    }

    fn tick_jump_flight(
        &mut self,
        mut j: JumpState,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        let Some(arc) = j.arc else {
            return (TickOutput::default(), StepOutcome::Failed);
        };
        let s = safe_scale(ctx.scale);
        let snap_tol = i64::from(scale_px(JUMP_SNAP_TOL_PX, s));
        let abort_tol = i64::from(scale_px(JUMP_ABORT_TOL_PX, s));
        let max_speed = MAX_FALL_VY * s;
        let apex_win_y = apex_window_y(arc, s);
        let dst = ctx.terrain.find_platform(j.plan.target, j.plan.land_foot.x);
        let target_broken = match dst {
            None => true,
            Some(p) => {
                let (dx, dy) = target_delta(p, j.plan.land_foot);
                dx > abort_tol || dy > abort_tol
            }
        };
        if target_broken {
            let t_cur = (j.phase_ms as f64 / 1000.0).min(arc.duration.max(0.0));
            let vy = arc.vy_at(t_cur) as f32;
            self.runner.plan.clear();
            return abort_to_drop(
                arc.vx as f32,
                vy,
                max_speed,
                ctx.window.y.min(apex_win_y),
                None,
            );
        }
        if !just_entered {
            j.phase_ms = j.phase_ms.saturating_add(dt_clamped);
        }
        let t_sec = j.phase_ms as f64 / 1000.0;
        if t_sec >= arc.duration {
            if let Some(p) = dst {
                let (dx, dy) = target_delta(p, j.plan.land_foot);
                if dx <= snap_tol && dy <= snap_tol {
                    let land_foot = Point::new(p.clamp_x(j.plan.land_foot.x), p.y);
                    let land_win = clamp_point(
                        foot_to_win(land_foot, &ctx.window, s),
                        &ctx.work,
                        &ctx.window,
                    );
                    let impact = landing_impact(arc.vy_at(arc.duration) as f32, s);
                    j.phase = JumpPhase::Landing;
                    j.phase_ms = 0;
                    j.phase_dur_ms = JUMP_LANDING_MIN_MS + self.next_rand() % JUMP_LANDING_EXTRA_MS;
                    self.runner.active.payload = ActionPayload::Jump(j);
                    self.recent_surfaces.record(p.id, now);
                    self.runner.cooldowns.set_action_cooldown(
                        Behavior::Jump,
                        now,
                        JUMP_COOLDOWN_MS,
                    );
                    return (
                        TickOutput {
                            move_to: Some(land_win),
                            landed: Some(LandingEvent {
                                impact,
                                // 主动跳跃落地不视为高处坠落，避免触发 `FlavorReason::Dropped`。
                                drop_height_logical: 0.0,
                                from_struggle: false,
                                surface: p.id,
                            }),
                        },
                        StepOutcome::Continue,
                    );
                }
            }
            // 抵达时目标偏差落在 (24*s, 120*s] 或已失效：不对齐过期 p1，转 Drop 自然落向下方平台。
            let (fx, fy) = arc.sample(arc.duration);
            let end_win = clamp_point(
                foot_to_win(
                    Point::new(fx.round() as i32, fy.round() as i32),
                    &ctx.window,
                    s,
                ),
                &ctx.work,
                &ctx.window,
            );
            let vy = arc.vy_at(arc.duration) as f32;
            self.runner.plan.clear();
            return abort_to_drop(
                arc.vx as f32,
                vy,
                max_speed,
                end_win.y.min(apex_win_y),
                Some(end_win),
            );
        }
        let (fx, fy) = arc.sample(t_sec);
        let win = clamp_point(
            foot_to_win(
                Point::new(fx.round() as i32, fy.round() as i32),
                &ctx.window,
                s,
            ),
            &ctx.work,
            &ctx.window,
        );
        self.runner.active.payload = ActionPayload::Jump(j);
        (
            TickOutput {
                move_to: (win != Point::new(ctx.window.x, ctx.window.y)).then_some(win),
                landed: None,
            },
            StepOutcome::Continue,
        )
    }

    fn tick_jump_landing(
        &mut self,
        mut j: JumpState,
        now: MonoMs,
        dt_clamped: u64,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        if !just_entered {
            j.phase_ms = j.phase_ms.saturating_add(dt_clamped);
        }
        if j.phase_ms >= j.phase_dur_ms {
            self.runner
                .cooldowns
                .mark_action_completed(Behavior::Jump, now);
            return (TickOutput::default(), StepOutcome::Done);
        }
        self.runner.active.payload = ActionPayload::Jump(j);
        (TickOutput::default(), StepOutcome::Continue)
    }
}
