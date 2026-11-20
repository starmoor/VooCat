//! 行为层的物理强制态（被拎起 `Held`、下落 `Drop`、跳跃 `Jump`）入口、支撑辅助与捂眼期间物理步进。

use crate::terrain::{TerrainMap, foot_to_win, win_to_foot};

use super::{state::PouncePhase, *};

const MAX_RELEASE_VY: f32 = 650.0;

impl BehaviorState {
    /// 左键拎起：清空当前计划与待办并立刻进入 `Held`（`started` 取最近已知 `MonoMs`）。
    pub fn start_drag(&mut self, now: Option<MonoMs>) {
        if self.current == Behavior::Held {
            return;
        }
        self.peek_roll = None;
        self.peek_restore = None;
        self.window_pass = None;
        self.runner.clear_queue();
        self.runner.active = ActiveAction {
            behavior: Behavior::Held,
            started: now,
            deadline: None,
            phase: 0.0,
            on_fail: StepFail::Abort,
            payload: ActionPayload::Held { struggled: false },
        };
        #[cfg(test)]
        let prev = self.current;
        self.current = Behavior::Held;
        #[cfg(test)]
        self.stats.record_behavior(prev, Behavior::Held);
        self.micros.sync_host(Behavior::Held);
        self.dizzy.reset_orbit();
        self.dizzy.reset_shake();
        self.pending_flavor = None;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.wander_idle_ms = 0;
    }

    /// 左键松手：从 `Held` 进入 `Drop`。若已在某可见平台 `[-4*s, +2*s]` 容差内（或低于地面线）则立刻吸附并开始 180ms 压扁缓冲。
    pub fn end_drag(
        &mut self,
        now: Option<MonoMs>,
        win_vel_y_logical: f32,
        window: Rect,
        terrain: &TerrainMap,
        scale: f32,
    ) -> Option<(Point, LandingEvent)> {
        let ActionPayload::Held { struggled } = self.runner.active.payload else {
            return None;
        };
        let s = safe_scale(scale);
        let raw_vy = if win_vel_y_logical.is_finite() {
            win_vel_y_logical * s
        } else {
            0.0
        };
        let vy = raw_vy.clamp(0.0, MAX_RELEASE_VY * s);
        self.enter_drop(now, vy, struggled, window, terrain, s)
    }

    /// 因失撑、关闭窗顶地形、跨屏悬空或读档悬空切入 `Drop(vx=0, vy=0)`，清空计划与待办。
    pub fn start_drop(
        &mut self,
        now: Option<MonoMs>,
        window: Rect,
        terrain: &TerrainMap,
        scale: f32,
    ) -> Option<(Point, LandingEvent)> {
        self.peek_roll = None;
        self.peek_restore = None;
        self.window_pass = None;
        self.runner.clear_queue();
        self.pending_flavor = None;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.enter_drop(now, 0.0, false, window, terrain, safe_scale(scale))
    }

    fn enter_drop(
        &mut self,
        now: Option<MonoMs>,
        vy: f32,
        struggled: bool,
        window: Rect,
        terrain: &TerrainMap,
        s: f32,
    ) -> Option<(Point, LandingEvent)> {
        self.dizzy.reset_orbit();
        self.dizzy.reset_shake();
        let foot = win_to_foot(Point::new(window.x, window.y), &window, s);
        let wf = terrain.work_floor();
        let snapped = (vy >= 0.0)
            .then(|| {
                terrain
                    .snap_on_entry(foot)
                    .or_else(|| (foot.y > wf.y).then_some(wf))
            })
            .flatten();
        if let Some(platform) = snapped {
            let area = terrain.area();
            let land_foot = Point::new(platform.clamp_x(foot.x), platform.y);
            let land_win = clamp_point(foot_to_win(land_foot, &window, s), &area, &window);
            let impact = geom::landing_impact(vy, s);
            let drop_height_logical =
                (i64::from(land_win.y) - i64::from(window.y)).max(0) as f32 / s;
            self.runner.active = ActiveAction {
                behavior: Behavior::Drop,
                started: now,
                deadline: None,
                phase: 0.0,
                on_fail: StepFail::Abort,
                payload: ActionPayload::Drop {
                    vx: 0.0,
                    vy: 0.0,
                    start_y: window.y,
                    from_struggle: struggled,
                    landing_ms: Some(0),
                    impact,
                },
            };
            #[cfg(test)]
            let prev = self.current;
            self.current = Behavior::Drop;
            #[cfg(test)]
            self.stats.record_behavior(prev, Behavior::Drop);
            self.micros.sync_host(Behavior::Drop);
            Some((
                land_win,
                LandingEvent {
                    impact,
                    drop_height_logical,
                    from_struggle: struggled,
                    surface: platform.id,
                },
            ))
        } else {
            self.runner.active = ActiveAction {
                behavior: Behavior::Drop,
                started: now,
                deadline: None,
                phase: 0.0,
                on_fail: StepFail::Abort,
                payload: ActionPayload::Drop {
                    vx: 0.0,
                    vy,
                    start_y: window.y,
                    from_struggle: struggled,
                    landing_ms: None,
                    impact: 0.0,
                },
            };
            #[cfg(test)]
            let prev = self.current;
            self.current = Behavior::Drop;
            #[cfg(test)]
            self.stats.record_behavior(prev, Behavior::Drop);
            self.micros.sync_host(Behavior::Drop);
            None
        }
    }

    /// 退出物理强制态（用于开箱启动或读档恢复）。
    pub fn cancel_physical(&mut self, now: MonoMs) {
        self.window_pass = None;
        self.clear_micros();
        if self.current.is_physical() {
            self.runner.clear_queue();
            self.enter_idle(now);
        }
    }

    /// 当前动作是否依赖脚下支撑面（`Jump` 仅蓄力/落地依赖，`Drop` 仅落地缓冲依赖）。
    pub fn requires_support(&self) -> bool {
        self.runner.active.requires_support()
    }

    /// 当前是否处于 `Pounce` 腾空扑击段（供世界层触发起跳音效）。
    pub fn is_pounce_in_flight(&self) -> bool {
        matches!(
            self.runner.active.payload,
            ActionPayload::Pounce(p) if p.phase == PouncePhase::Flight
        )
    }

    /// 当前是否处于离地滞空状态（被拎起、自由坠落、跳跃飞行、扑跃腾空）；期间不得渲染地面接触影。
    pub fn is_airborne(&self) -> bool {
        self.is_held()
            || matches!(
                self.runner.active.payload,
                ActionPayload::Drop {
                    landing_ms: None,
                    ..
                }
            )
            || self.is_jump_in_flight()
            || self.is_pounce_in_flight()
    }

    /// 当前是否正在播放打喷嚏微动作（供世界层触发 `SoundCue::Sneeze`）。
    pub fn is_sneezing(&self) -> bool {
        self.micros
            .expressive_slot
            .is_some_and(|m| m.id == MicroId::Sneeze)
    }

    /// 当前主动作相位（弧度），用于打字敲击等周期音效采样。
    pub fn active_phase(&self) -> f32 {
        self.runner.active.phase
    }

    /// 随窗平移时同步偏移 `Walk` 目标点并夹回当前平台安全带。
    pub fn shift_walk_target(&mut self, dx: i32, min_win_x: i32, max_win_x: i32, win_y: i32) {
        if let ActionPayload::Walk { target, .. } = &mut self.runner.active.payload {
            let hi = max_win_x.max(min_win_x);
            target.x = target.x.saturating_add(dx).clamp(min_win_x, hi);
            target.y = win_y;
        }
    }

    /// 布局切换或瞬移时清零下落速度，避免跨屏产生虚假惯性。
    pub fn zero_drop_velocity(&mut self) {
        if let ActionPayload::Drop { vx, vy, .. } = &mut self.runner.active.payload {
            *vx = 0.0;
            *vy = 0.0;
        }
    }

    /// 捂眼或密码框聚焦期间仍推进 `Held`/`Drop`/`Jump` 的物理步进，跳过微动作、待办、抢占与自主调度。
    pub fn tick_physical(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> TickOutput {
        self.micros.clear();
        self.dizzy.clear();
        if !self.current.is_physical() {
            return TickOutput::default();
        }
        self.runner.active.ensure_started(now);
        let dt_clamped = dt_ms.min(250);
        let policy = self.ambient_policy(ctx);
        let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, false);
        match outcome {
            StepOutcome::Transition(step) => self.enter_step(step, now, ctx),
            StepOutcome::Done | StepOutcome::Failed => {
                self.runner.plan.clear();
                self.enter_idle(now);
            }
            StepOutcome::Continue => {}
        }
        out
    }

    /// 推进 `Pounce`：蓄力扭屁股 -> `FALL_G` 重力前扑位移 -> 落地压扁缓冲并回传 `LandingEvent`。
    pub(super) fn tick_pounce(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        expired: bool,
    ) -> (TickOutput, StepOutcome) {
        const POUNCE_ANTICIPATION_MS: u64 = 260;
        const POUNCE_LANDING_MS: u64 = 160;
        const POUNCE_MAX_PHYS_DT: f32 = 0.25;

        let ActionPayload::Pounce(mut p) = self.runner.active.payload else {
            if expired {
                self.last_embarrassed_at = Some(now);
                self.runner
                    .cooldowns
                    .mark_action_completed(Behavior::Pounce, now);
                return (TickOutput::default(), StepOutcome::Done);
            }
            return (TickOutput::default(), StepOutcome::Continue);
        };

        // 兜底截止：若外部时钟一次性跨过截止点（如单元测试跳跃推进），干净收尾并落回地面。
        if expired {
            let land_x = (p.x.round() as i32).clamp(p.min_x, p.max_x);
            let land_win = clamp_point(Point::new(land_x, p.ground_y), &ctx.work, &ctx.window);
            let landed = (p.phase != PouncePhase::Landing).then_some(LandingEvent {
                impact: p.impact.max(0.35),
                drop_height_logical: 0.0,
                from_struggle: false,
                surface: p.surface,
            });
            self.last_embarrassed_at = Some(now);
            self.runner
                .cooldowns
                .mark_action_completed(Behavior::Pounce, now);
            return (
                TickOutput {
                    move_to: (land_win != Point::new(ctx.window.x, ctx.window.y))
                        .then_some(land_win),
                    landed,
                },
                StepOutcome::Done,
            );
        }

        let s = safe_scale(ctx.scale);
        let mut out = TickOutput::default();
        match p.phase {
            PouncePhase::Anticipation => {
                p.phase_ms = p.phase_ms.saturating_add(dt_clamped);
                if p.phase_ms >= POUNCE_ANTICIPATION_MS {
                    p.phase = PouncePhase::Flight;
                    p.phase_ms = 0;
                }
            }
            PouncePhase::Flight => {
                p.phase_ms = p.phase_ms.saturating_add(dt_clamped);
                if dt_clamped > 0 {
                    // 若起跳平台仍在地形图中，实时对齐其安全边界；若窗顶消失则回退工作区地面。
                    if let Some(plat) = ctx.terrain.platforms().iter().find(|pl| pl.id == p.surface)
                    {
                        if plat.id.is_work_floor() {
                            let (bmin, bmax, gy) = grounded_bounds(ctx);
                            p.min_x = p.min_x.max(bmin);
                            p.max_x = p.max_x.min(bmax).max(p.min_x);
                            p.ground_y = gy;
                        } else {
                            let half = crate::terrain::half_win_w(&ctx.window);
                            let min_wx = plat.safe_l.saturating_sub(half);
                            let max_wx = plat.safe_r.saturating_sub(half).max(min_wx);
                            let gy = foot_to_win(Point::new(plat.safe_l, plat.y), &ctx.window, s).y;
                            p.min_x = min_wx;
                            p.max_x = max_wx;
                            p.ground_y = gy;
                        }
                    } else {
                        let wf = ctx.terrain.work_floor();
                        p.surface = wf.id;
                        p.ground_y = floor_y(&ctx.work, &ctx.window);
                        p.min_x = ctx.work.x;
                        p.max_x = ctx
                            .work
                            .right()
                            .saturating_sub(ctx.window.w)
                            .max(ctx.work.x);
                    }

                    let phys_dt = (dt_clamped as f32 / 1000.0).min(POUNCE_MAX_PHYS_DT);
                    p.vy = (p.vy + FALL_G * s * phys_dt).clamp(-MAX_FALL_VY * s, MAX_FALL_VY * s);
                    let next_x = (p.x + p.vx * phys_dt).clamp(p.min_x as f32, p.max_x as f32);
                    if (next_x <= p.min_x as f32 && p.vx < 0.0)
                        || (next_x >= p.max_x as f32 && p.vx > 0.0)
                    {
                        p.vx = 0.0;
                    }
                    let mut next_y = p.y + p.vy * phys_dt;
                    if next_y < ctx.work.y as f32 {
                        next_y = ctx.work.y as f32;
                        if p.vy < 0.0 {
                            p.vy = 0.0;
                        }
                    }
                    p.x = next_x;
                    if p.vy >= 0.0 && next_y >= p.ground_y as f32 {
                        let impact = geom::landing_impact(p.vy, s).clamp(0.30, 0.85);
                        p.y = p.ground_y as f32;
                        p.vx = 0.0;
                        p.vy = 0.0;
                        p.impact = impact;
                        p.phase = PouncePhase::Landing;
                        p.phase_ms = 0;
                        let land_win = clamp_point(
                            Point::new(p.x.round() as i32, p.ground_y),
                            &ctx.work,
                            &ctx.window,
                        );
                        out = TickOutput {
                            move_to: Some(land_win),
                            landed: Some(LandingEvent {
                                impact,
                                drop_height_logical: 0.0,
                                from_struggle: false,
                                surface: p.surface,
                            }),
                        };
                    } else {
                        p.y = next_y;
                        let next_win = clamp_point(
                            Point::new(p.x.round() as i32, p.y.round() as i32),
                            &ctx.work,
                            &ctx.window,
                        );
                        out.move_to = Some(next_win);
                    }
                }
            }
            PouncePhase::Landing => {
                p.phase_ms = p.phase_ms.saturating_add(dt_clamped);
                if p.phase_ms >= POUNCE_LANDING_MS {
                    self.last_embarrassed_at = Some(now);
                    self.runner
                        .cooldowns
                        .mark_action_completed(Behavior::Pounce, now);
                    self.runner.active.payload = ActionPayload::Pounce(p);
                    return (out, StepOutcome::Done);
                }
            }
        }
        self.runner.active.payload = ActionPayload::Pounce(p);
        (out, StepOutcome::Continue)
    }
}

#[cfg(test)]
impl BehaviorState {
    pub(crate) fn set_drop_velocity_for_test(&mut self, new_vx: f32, new_vy: f32) {
        if let ActionPayload::Drop { vx, vy, .. } = &mut self.runner.active.payload {
            *vx = new_vx;
            *vy = new_vy;
        }
    }

    pub(crate) fn force_behavior_for_test(
        &mut self,
        behavior: Behavior,
        now: MonoMs,
        ctx: &Context,
    ) {
        self.enter_step(
            PlanStep::new(behavior, ActionPayload::None, StepFail::Abort),
            now,
            ctx,
        );
    }

    pub(crate) fn walk_target_for_test(&self) -> Option<(Option<MonoMs>, Point)> {
        self.runner
            .active
            .walk_target()
            .map(|target| (self.runner.active.started, target))
    }
}
