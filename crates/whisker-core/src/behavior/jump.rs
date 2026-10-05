//! 跳跃生命周期与调度：蓄力/飞行/落地三阶段推进、起跳包络复核、自主跳跃抽样与 `sim-jump` 规划。

use crate::terrain::{
    JUMP_APPROACH_TOL, JUMP_LAND_JITTER, JumpCandidate, Platform, SurfaceId, classify_jump,
    foot_off_y, foot_to_win, is_contiguous, scale_px, win_to_foot,
};

use super::{
    geom::{landing_impact, try_current_platform},
    jump_arc::solve_parabola,
    *,
};

/// 自主跳跃冷却时长（毫秒）。
pub(super) const JUMP_COOLDOWN_MS: u64 = 18_000;
const JUMP_ANTICIPATION_MIN_MS: u64 = 160;
const JUMP_ANTICIPATION_EXTRA_MS: u64 = 61;
const JUMP_LANDING_MIN_MS: u64 = 180;
const JUMP_LANDING_EXTRA_MS: u64 = 61;
const JUMP_SNAP_TOL_PX: f32 = 24.0;
const JUMP_ABORT_TOL_PX: f32 = 120.0;
const RECENT_SURFACE_PENALTY: f64 = 0.2;

fn target_delta(p: Platform, land_foot: Point) -> (i64, i64) {
    let cx = p.clamp_x(land_foot.x);
    (
        (i64::from(cx) - i64::from(land_foot.x)).abs(),
        (i64::from(p.y) - i64::from(land_foot.y)).abs(),
    )
}

/// 校验起跳面未变且未失效、目标仍在贴合容差内、实际起落点满足 1-hop 包络且抛物线有解。
fn validate_jump_launch(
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
    classify_jump(dx_log, up_log, same_surface, contiguous)?;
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
    pub fn is_jump_in_flight(&self) -> bool {
        matches!(
            self.runner.active.payload,
            ActionPayload::Jump(JumpState {
                phase: JumpPhase::Flight,
                ..
            })
        )
    }

    pub fn jump_phase(&self) -> Option<JumpPhase> {
        match self.runner.active.payload {
            ActionPayload::Jump(j) => Some(j.phase),
            _ => None,
        }
    }

    pub fn jump_target(&self) -> Option<SurfaceId> {
        match self.runner.active.payload {
            ActionPayload::Jump(j) => Some(j.plan.target),
            _ => None,
        }
    }

    pub fn jump_target_window(&self) -> Option<u64> {
        self.jump_target().and_then(SurfaceId::window_id)
    }

    pub fn clear_recent_surfaces(&mut self) {
        self.recent_surfaces.clear();
    }

    /// 供 `sim-jump` 调试命令调用：无视 1200ms 稳定门控，立即规划并启动一次 1-hop 跳跃。
    /// `target_window_id` 为 `Some(0)` 时指向 `WorkFloor`，`Some(id)` 指向指定窗，`None` 自动挑第一个可达目标（在地面时优先窗顶）。
    pub fn request_jump(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<JumpCandidate, &'static str> {
        if self.current.is_physical() {
            return Err("当前处于物理强制态，无法发起跳跃");
        }
        let cur = try_current_platform(ctx).ok_or("当前支撑面已失效，无法发起跳跃")?;
        let cur_foot = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        );
        let cands = ctx
            .terrain
            .reachable_jumps(&cur, cur_foot.x, now, false, None);
        let picked = match target_window_id {
            Some(0) => cands.into_iter().find(|c| c.target.is_work_floor()),
            Some(wid) => cands
                .into_iter()
                .find(|c| c.target.window_id() == Some(wid)),
            None => {
                if cur.id.is_work_floor() {
                    cands.into_iter().find(|c| !c.target.is_work_floor())
                } else {
                    cands.into_iter().next()
                }
            }
        }
        .ok_or("当前没有可达的跳跃目标平台")?;
        if self.begin_jump_plan(picked, picked.land_x, now, ctx, None, None) {
            Ok(picked)
        } else {
            Err("目标跳跃抛物线无合法解")
        }
    }

    pub(super) fn autonomous_jump_candidates(
        &self,
        now: MonoMs,
        ctx: &Context,
    ) -> Vec<JumpCandidate> {
        let Some(cur) = try_current_platform(ctx) else {
            return Vec::new();
        };
        let cur_foot = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        );
        ctx.terrain
            .reachable_jumps(&cur, cur_foot.x, now, true, None)
            .into_iter()
            .filter(|c| {
                solve_parabola(
                    Point::new(c.takeoff_x, cur.y),
                    Point::new(c.land_x, c.land_y),
                    ctx.work.y,
                    ctx.scale,
                )
                .is_some()
            })
            .collect()
    }

    pub(super) fn pick_and_start_autonomous_jump(
        &mut self,
        cands: &[JumpCandidate],
        now: MonoMs,
        ctx: &Context,
    ) -> bool {
        if cands.is_empty() {
            return false;
        }
        let weights: Vec<f64> = cands
            .iter()
            .map(|c| {
                let recency = if self.recent_surfaces.visited_recently(c.target, now) {
                    RECENT_SURFACE_PENALTY
                } else {
                    1.0
                };
                // 在地面时略偏向跳上窗顶，在窗顶时保持均衡。
                let bonus = if ctx.support.is_none_or(SurfaceId::is_work_floor)
                    && !c.target.is_work_floor()
                {
                    1.4
                } else {
                    1.0
                };
                recency * bonus
            })
            .collect();
        let total: f64 = weights.iter().sum();
        let mut pick = cands[0];
        if total > 0.0 {
            let roll = self.next_unit_f64() * total;
            let mut acc = 0.0;
            for (c, w) in cands.iter().zip(weights) {
                acc += w;
                if roll < acc {
                    pick = *c;
                    break;
                }
            }
        }
        let jittered = self.jitter_land_x(pick, ctx);
        self.begin_jump_plan(pick, jittered, now, ctx, None, None)
    }

    fn jitter_land_x(&mut self, cand: JumpCandidate, ctx: &Context) -> i32 {
        let Some(dst) = ctx.terrain.find_platform(cand.target, cand.land_x) else {
            return cand.land_x;
        };
        let Some(cur) = try_current_platform(ctx) else {
            return cand.land_x;
        };
        let s = f64::from(safe_scale(ctx.scale));
        let radius = (f64::from(JUMP_LAND_JITTER) * s).round();
        let delta = ((self.next_unit_f64() * 2.0 - 1.0) * radius).round() as i32;
        let candidate_x = dst.clamp_x(cand.land_x.saturating_add(delta));
        let same_surface = dst.id == cur.id;
        let contiguous = is_contiguous(cur, dst);
        let dx = (i64::from(candidate_x) - i64::from(cand.takeoff_x)).abs() as f64 / s;
        let up = (i64::from(cur.y) - i64::from(dst.y)) as f64 / s;
        if classify_jump(dx, up, same_surface, contiguous).is_some()
            && solve_parabola(
                Point::new(cand.takeoff_x, cur.y),
                Point::new(candidate_x, dst.y),
                ctx.work.y,
                ctx.scale,
            )
            .is_some()
        {
            candidate_x
        } else {
            cand.land_x
        }
    }

    /// 编排 `[Walk(JumpApproach)?, Jump, tail?, tail2?]`；`Walk` 与 `Jump` 均设 `StepFail::Abort`。
    /// 仅在真正进入 `Walk`（需助跑）或 `Jump`（原地起跳）时返回 `true`。
    pub(super) fn begin_jump_plan(
        &mut self,
        cand: JumpCandidate,
        land_x: i32,
        now: MonoMs,
        ctx: &Context,
        tail: Option<PlanStep>,
        tail2: Option<PlanStep>,
    ) -> bool {
        let Some(cur) = try_current_platform(ctx) else {
            return false;
        };
        let p0 = Point::new(cand.takeoff_x, cur.y);
        let p1 = Point::new(land_x, cand.land_y);
        if solve_parabola(p0, p1, ctx.work.y, ctx.scale).is_none() {
            return false;
        }
        let plan = JumpPlan {
            kind: cand.kind,
            target: cand.target,
            target_seg: cand.target_seg,
            takeoff_x: cand.takeoff_x,
            land_foot: p1,
        };
        let planned_state = JumpState::planned(plan, cur.id);
        let cur_foot = win_to_foot(
            Point::new(ctx.window.x, ctx.window.y),
            &ctx.window,
            ctx.scale,
        );
        let tol = i64::from(scale_px(JUMP_APPROACH_TOL, ctx.scale));
        let mut need_approach = (i64::from(cand.takeoff_x) - i64::from(cur_foot.x)).abs() > tol;
        // 即使落在容差内，若实际脚底位置在边界 dx 上无法通过严格包络复核，仍先走完助跑。
        if !need_approach && validate_jump_launch(ctx, &planned_state).is_none() {
            need_approach = true;
        }
        let jump_step = PlanStep::new(
            Behavior::Jump,
            ActionPayload::Jump(planned_state),
            StepFail::Abort,
        );

        self.runner.plan.clear();
        if need_approach {
            let walk_win = clamp_point(
                foot_to_win(Point::new(cand.takeoff_x, cur.y), &ctx.window, ctx.scale),
                &ctx.work,
                &ctx.window,
            );
            let _ = self.runner.plan.push(jump_step);
            if let Some(s) = tail {
                let _ = self.runner.plan.push(s);
            }
            if let Some(s) = tail2 {
                let _ = self.runner.plan.push(s);
            }
            self.enter_step(
                PlanStep::new(
                    Behavior::Walk,
                    ActionPayload::walk(walk_win, WalkPurpose::JumpApproach),
                    StepFail::Abort,
                ),
                now,
                ctx,
            );
            self.current == Behavior::Walk
        } else {
            if let Some(s) = tail {
                let _ = self.runner.plan.push(s);
            }
            if let Some(s) = tail2 {
                let _ = self.runner.plan.push(s);
            }
            self.enter_step(jump_step, now, ctx);
            self.current == Behavior::Jump
        }
    }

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
