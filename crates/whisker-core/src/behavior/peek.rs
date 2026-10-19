//! 窗后与屏幕边缘探头动作：在地面障碍窗或屏幕左右边缘触发躲藏、三段式滑入探头/停留/退回、姿态合成与调试直触。

use crate::{
    pose::SCENE_SIZE,
    terrain::{
        blocking_windows, enclosing_blocking_window, first_blocking_window, half_win_w,
        padded_blocker_x, scale_px, work_floor_foot_y,
    },
};

use super::{state::PeekAnchor, *};

/// 自主触发探头的冷却时长（毫秒）。
pub(super) const PEEK_COOLDOWN_MS: u64 = 18_000;
/// 探头滑入窗后阶段时长（毫秒）。
pub const PEEK_TUCK_MS: u64 = 520;
/// 探头退回窗外阶段时长（毫秒）。
pub const PEEK_RETREAT_MS: u64 = 460;
const PEEK_MIN_DUR_MS: u64 = 3600;
const PEEK_DUR_EXTRA_MS: u64 = 1200;
/// 朝右站立时窗口边缘对应的逻辑裁剪横坐标（`x < 112` 的躯干与四肢藏入窗后，`x >= 112` 的头耳露出）。
pub const PEEK_CUT_X: f32 = 112.0;
/// 遇到可跳障碍窗时触发探头的百分比概率（`0..=100`）。
const PEEK_CHANCE_REACHABLE: u64 = 35;
/// 遇到不可跳障碍窗时触发探头的百分比概率（`0..=100`）。
const PEEK_CHANCE_BLOCKED: u64 = 50;
/// 自主漫步贴近屏幕左右边缘时触发探头的百分比概率（`0..=100`）。
const PEEK_CHANCE_SCREEN_EDGE: u64 = 30;
/// 判定当前窗口已贴近屏幕左右边缘的容差（逻辑像素）。
const PEEK_SCREEN_EDGE_TOL: f32 = 8.0;
/// 允许藏身的最小窗口宽度（逻辑像素）。
const PEEK_MIN_WIN_W: f32 = 100.0;
/// 窗口顶边至少高于地面脚线的逻辑像素，确保能遮住躯干与尾巴。
const PEEK_MIN_WIN_TOP_H: f32 = 88.0;
/// 窗口底边允许高于地面脚线的最大逻辑像素。
const PEEK_MAX_BOTTOM_GAP: f32 = 24.0;
/// 调试按钮直触探头时自动走去窗边的最大距离（逻辑像素）。
const PEEK_DEBUG_RANGE: f32 = 320.0;
/// 调试按钮直触探头时直接原地进入探头的贴边容差（逻辑像素）。
const PEEK_DEBUG_SNAP: f32 = 16.0;
/// 探头期间允许窗口边缘小幅跟随偏移的容差（逻辑像素）。
const PEEK_EDGE_FOLLOW_TOL: f32 = 16.0;

/// 计算窗口 `rect` 某侧边缘（`from_left = true` 表示猫在窗左、探头朝左）的探头几何计划。
pub(super) fn plan_peek_for_window(
    rect: Rect,
    window: SurfaceId,
    from_left: bool,
    ctx: &Context,
) -> Option<PeekState> {
    if !ctx.window_terrain
        || ctx.do_not_disturb
        || ctx.support.is_some_and(|id| !id.is_work_floor())
    {
        return None;
    }
    let s = safe_scale(ctx.scale);
    let wf_y = work_floor_foot_y(&ctx.work, &ctx.window, s);
    if rect.w < scale_px(PEEK_MIN_WIN_W, s)
        || rect.y > wf_y.saturating_sub(scale_px(PEEK_MIN_WIN_TOP_H, s))
        || rect.bottom() < wf_y.saturating_sub(scale_px(PEEK_MAX_BOTTOM_GAP, s))
    {
        return None;
    }
    let (min_x, max_x, _) = grounded_bounds(ctx);
    let hw = half_win_w(&ctx.window);
    let (pad_l, pad_r) = padded_blocker_x(rect, s);
    let retreat_fx = if from_left { pad_l } else { pad_r };
    let raw_retreat = retreat_fx.saturating_sub(hw);
    if raw_retreat < min_x || raw_retreat > max_x {
        return None;
    }
    let (edge_x, peek_win_x) = if from_left {
        (
            rect.x,
            rect.x
                .saturating_sub(scale_px(SCENE_SIZE.0 - PEEK_CUT_X, s)),
        )
    } else {
        (
            rect.right(),
            rect.right().saturating_sub(scale_px(PEEK_CUT_X, s)),
        )
    };
    if peek_win_x < min_x || peek_win_x > max_x {
        return None;
    }
    Some(PeekState {
        anchor: PeekAnchor::Window(window),
        edge_x,
        from_left,
        retreat_win_x: raw_retreat,
        peek_win_x,
        elapsed_ms: 0,
        duration_ms: PEEK_MIN_DUR_MS,
    })
}

/// 计算屏幕左/右边缘（`left = true` 表示贴屏幕左缘、朝右探头）的探头计划。
pub(super) fn plan_screen_edge_peek(left: bool, ctx: &Context) -> Option<PeekState> {
    if ctx.do_not_disturb
        || ctx.support.is_some_and(|id| !id.is_work_floor())
        || ctx.work.w <= ctx.window.w
    {
        return None;
    }
    let (min_x, max_x, _) = grounded_bounds(ctx);
    let win_x = if left { min_x } else { max_x };
    let edge_x = if left { ctx.work.x } else { ctx.work.right() };
    if ctx.window_terrain {
        let s = safe_scale(ctx.scale);
        let blockers = blocking_windows(&ctx.perception.windows, ctx.work, ctx.window, s);
        let fx = win_x.saturating_add(half_win_w(&ctx.window));
        if enclosing_blocking_window(&blockers, fx, s).is_some() {
            return None;
        }
    }
    Some(PeekState {
        anchor: PeekAnchor::ScreenEdge { left },
        edge_x,
        from_left: !left,
        retreat_win_x: win_x,
        peek_win_x: win_x,
        elapsed_ms: 0,
        duration_ms: PEEK_MIN_DUR_MS,
    })
}

pub(super) fn find_live_window<'a>(
    ctx: &Context<'a>,
    id: SurfaceId,
) -> Option<&'a crate::perceive::WindowInfo> {
    let SurfaceId::WindowTop { id: wid, pid } = id else {
        return None;
    };
    crate::terrain::find_floating_window(&ctx.perception.windows, wid, pid, ctx.work, ctx.scale)
}

fn peek_hold_weight(elapsed_ms: u64, duration_ms: u64) -> f32 {
    let dur = duration_ms.max(PEEK_TUCK_MS + PEEK_RETREAT_MS + 1);
    let tuck_u = smoothstep((elapsed_ms as f32 / PEEK_TUCK_MS as f32).clamp(0.0, 1.0));
    let retreat_start = dur.saturating_sub(PEEK_RETREAT_MS);
    let retreat_u = if elapsed_ms >= retreat_start {
        smoothstep(((elapsed_ms - retreat_start) as f32 / PEEK_RETREAT_MS as f32).clamp(0.0, 1.0))
    } else {
        0.0
    };
    (tuck_u * (1.0 - retreat_u)).clamp(0.0, 1.0)
}

impl BehaviorState {
    /// 当前是否正在窗后探头，若是则返回被遮挡窗口的 `SurfaceId`（屏幕边缘探头返回 `None`）。
    pub fn peek_window(&self) -> Option<SurfaceId> {
        match self.runner.active.payload {
            ActionPayload::Peek(PeekState {
                anchor: PeekAnchor::Window(window),
                ..
            }) if self.current == Behavior::Peek => Some(window),
            _ => None,
        }
    }

    /// 当前正在探头依赖的窗口句柄（非窗后探头时为 `None`）。
    pub fn peek_window_id(&self) -> Option<u64> {
        self.peek_window().and_then(SurfaceId::window_id)
    }

    /// 若当前正处于窗后探头，返回 `(遮挡窗口, 安全退回窗口 X)`。
    pub fn peek_restore_info(&self) -> Option<(SurfaceId, i32)> {
        match self.runner.active.payload {
            ActionPayload::Peek(PeekState {
                anchor: PeekAnchor::Window(window),
                retreat_win_x,
                ..
            }) if self.current == Behavior::Peek => Some((window, retreat_win_x)),
            _ => None,
        }
    }

    /// 取出并清空待执行的安全退回信息（供 `World` 在非拖拽打断时移回窗外）。
    pub fn take_peek_restore(&mut self) -> Option<(SurfaceId, i32)> {
        self.peek_restore.take()
    }

    /// 若即将离开 `Peek`，记录退回窗外所需坐标（拖拽入口不调用）。
    pub(super) fn record_peek_exit_if_needed(&mut self) {
        if let Some(info) = self.peek_restore_info() {
            self.peek_restore = Some(info);
        }
    }

    /// 原地中止探头且不回弹旧退回点（用于调试面板手动改动窗口坐标）。
    pub fn cancel_peek_in_place(&mut self, now: MonoMs) {
        self.peek_roll = None;
        self.peek_restore = None;
        if self.current == Behavior::Peek {
            self.runner.clear_queue();
            self.runner.active = ActiveAction::idle(now, MonoMs(now.0.saturating_add(IDLE_MIN_MS)));
            self.current = Behavior::Idle;
            self.micros.sync_host(Behavior::Idle);
        }
    }

    /// 在地面自由漫步靠近同一障碍窗时只掷一次探头概率，命中且几何合法时返回计划。
    pub(super) fn try_roll_peek_at_blocker(
        &mut self,
        blocker: crate::terrain::BlockingWindow,
        from_left: bool,
        reachable: bool,
        now: MonoMs,
        ctx: &Context,
    ) -> Option<PeekState> {
        if self.ambient_policy(ctx) == AmbientPolicy::Quiet {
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
    pub(super) fn try_roll_screen_edge_peek(
        &mut self,
        now: MonoMs,
        ctx: &Context,
    ) -> Option<PeekState> {
        if self.ambient_policy(ctx) == AmbientPolicy::Quiet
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

    /// 立即切入探头动作，清空旧计划与待办。
    pub(super) fn begin_peek(&mut self, plan: PeekState, now: MonoMs, ctx: &Context) -> bool {
        self.runner.plan.clear();
        self.runner.pending = None;
        self.enter_step(
            PlanStep::new(Behavior::Peek, ActionPayload::Peek(plan), StepFail::Abort),
            now,
            ctx,
        );
        self.current == Behavior::Peek
    }

    /// 进入 `Behavior::Peek` 前复核锚点（窗口或屏幕边缘）并锁定朝向、时长与冷却。
    pub(super) fn prepare_peek_state(
        &mut self,
        state: &mut PeekState,
        now: MonoMs,
        ctx: &Context,
    ) -> bool {
        let mut fresh = match state.anchor {
            PeekAnchor::Window(window) => {
                let Some(win) = find_live_window(ctx, window) else {
                    return false;
                };
                let Some(plan) = plan_peek_for_window(win.rect, window, state.from_left, ctx)
                else {
                    return false;
                };
                plan
            }
            PeekAnchor::ScreenEdge { left } => {
                let Some(plan) = plan_screen_edge_peek(left, ctx) else {
                    return false;
                };
                plan
            }
        };
        fresh.duration_ms = PEEK_MIN_DUR_MS + self.next_rand() % PEEK_DUR_EXTRA_MS;
        fresh.elapsed_ms = 0;
        *state = fresh;
        self.facing_left = fresh.from_left;
        self.runner
            .cooldowns
            .set_action_cooldown(Behavior::Peek, now, PEEK_COOLDOWN_MS);
        true
    }

    /// 供调试面板直触探头：优先找附近合法窗口边缘，无窗时回退至最近的合法屏幕左右边缘。
    pub(super) fn debug_trigger_peek(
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

    /// 推进探头动作：跟踪窗口或屏幕边缘并在滑入/停留/退回间平滑过渡。
    pub(super) fn tick_peek(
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
    pub(super) fn apply_peek_pose(&self, t: f32, pose: &mut Pose) {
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
