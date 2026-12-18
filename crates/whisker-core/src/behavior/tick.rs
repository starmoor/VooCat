//! 行为状态机的主循环推进（`tick`）、身体形态、头部位置、姿态合成与理毛权重计算。

use super::*;

/// 连续无打扰待机从 `Stand` 转为 `Sit` 的阈值（秒）。
const IDLE_SIT_AFTER_SECS: f32 = 5.0;
/// 常规模式下连续无打扰待机从 `Sit` 转为 `Lie` 的阈值（秒）。
const IDLE_LIE_AFTER_SECS: f32 = 120.0;
/// 安静模式（`AmbientPolicy::Quiet`）下连续无打扰待机从 `Sit` 转为 `Lie` 的阈值（秒）。
const IDLE_LIE_QUIET_SECS: f32 = 45.0;

impl BehaviorState {
    /// 按显式 `dt_ms` 推进一拍。返回窗口新位置与落地事件。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> TickOutput {
        self.runner.active.ensure_started(now);
        let dt_slow = dt_ms.min(5000);
        let dt_clamped = dt_ms.min(250);
        let dt = dt_clamped as f32 / 1000.0;
        let p = ctx.perception;

        // 走到一半显示器布局或窗顶边界可能变了，旧目标落在支撑范围外就永远走不到。
        // 仅在当前支撑面有效时重夹，避免失撑宽限期内把 Walk.target 覆写为原地而误判抵达。
        if try_current_platform(ctx).is_some()
            && let ActionPayload::Walk { target, .. } = &mut self.runner.active.payload
        {
            *target = clamp_walk_target(*target, ctx);
        }

        // 慢节奏计时沿用 <= 5000ms 上限，保持既有大步长测试与节奏一致。
        if p.activity > 0.3 {
            self.active_ms = self.active_ms.saturating_add(dt_slow);
        } else if p.activity < 0.05 {
            self.active_ms = 0;
        }
        if self.current != Behavior::Sleep {
            self.awake_ms = self.awake_ms.saturating_add(dt_slow);
        }
        if self.current == Behavior::Idle {
            self.wander_idle_ms = self.wander_idle_ms.saturating_add(dt_slow);
        }

        // 话还挂在头上的时候不起回窝的念头，防止刚叫醒下一拍又睡回。
        let speaking = self.bubble.as_ref().is_some_and(|b| b.is_active(now));
        let sleep_fatigue = modulate::circadian_sleep_fatigue_threshold(self.day_phase());
        self.wants_sleep = !speaking
            && (ctx.needs.fatigue >= sleep_fatigue
                || self.awake_ms >= self.awake_budget_for_fatigue(ctx.needs.fatigue));

        // 光标互动兴趣：安静模式下不攒兴趣；常规下需先在互动区内停留满阈值且晃动够快。
        let policy = self.ambient_policy(ctx);
        self.last_ambient_quiet = policy == AmbientPolicy::Quiet;
        self.tick_dizzy(now, dt_clamped, ctx, policy);
        let head = self.body_mode(now).head_center();
        let scale = safe_scale(ctx.scale);
        let attentive = matches!(self.current, Behavior::Idle | Behavior::Watch);
        let anchor_x = ctx.window.x.saturating_add(ctx.window.w / 2) as f32;
        let anchor_y = head_y(ctx, head) as f32;
        let near_cursor = policy != AmbientPolicy::Quiet
            && !ctx.do_not_disturb
            && !self.dizzy.is_active()
            && attentive
            && p.input_available
            && p.cursor.is_some_and(|c| {
                let d = (c.x as f32 - anchor_x).hypot(c.y as f32 - anchor_y);
                d.is_finite() && d <= INTERACT_RANGE * scale
            });
        if near_cursor {
            self.near_cursor_ms = self.near_cursor_ms.saturating_add(dt_clamped);
        } else {
            self.near_cursor_ms = self
                .near_cursor_ms
                .saturating_sub(dt_clamped.saturating_mul(3));
        }
        let speed_logical = p.cursor_speed / scale;
        let exciting = near_cursor
            && self.near_cursor_ms >= INTERACT_DWELL_MS
            && speed_logical > INTEREST_SPEED;
        if exciting {
            let lively = ctx.personality.effective_lively(&ctx.needs, ctx.age_months);
            let rate = modulate::chase_mod(lively, &ctx.needs);
            self.interest = (self.interest + dt * rate * (0.3 + speed_logical / 900.0)).min(1.0);
        } else if !matches!(self.current, Behavior::ChaseCursor | Behavior::Pounce) {
            self.interest = (self.interest - dt * 0.4).max(0.0);
        }

        if self.current != Behavior::Walk && self.window_pass.is_some() {
            self.refresh_sheltered_window_pass(ctx, ctx.perception.password_focus);
        }
        // 步骤 2：消费单槽待办请求。
        self.drain_pending(now, ctx);

        // 步骤 3–5：若当前为 Idle，先检查同伴传染与选择；切入新动作后立刻推进首帧位移与朝向。
        if self.current == Behavior::Idle {
            self.tick_contagion(now, ctx, policy);
            if self.current == Behavior::Idle {
                let expired = self.runner.active.is_expired(now);
                self.select_next(now, ctx, expired);
            }
            if self.current != Behavior::Idle {
                let prev = self.current;
                let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, true);
                match outcome {
                    StepOutcome::Transition(step) => self.enter_step(step, now, ctx),
                    StepOutcome::Continue => self.tick_micros(now, dt_clamped, ctx, policy),
                    StepOutcome::Done => {
                        self.advance_plan_or_select(now, ctx);
                        self.maybe_tilt_after_pounce_miss(prev, now, ctx);
                    }
                    StepOutcome::Failed => {
                        if self.runner.active.on_fail == StepFail::Abort {
                            self.runner.plan.clear();
                        }
                        self.enter_idle(now);
                        self.maybe_tilt_after_pounce_miss(prev, now, ctx);
                    }
                }
                return out;
            }
            self.tick_micros(now, dt_clamped, ctx, policy);
            return TickOutput::default();
        }

        let prev = self.current;
        let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, false);
        match outcome {
            StepOutcome::Continue => {
                self.check_preempt(now, ctx, policy);
                self.tick_micros(now, dt_clamped, ctx, policy);
            }
            StepOutcome::Transition(step) => {
                self.enter_step(step, now, ctx);
            }
            StepOutcome::Done => {
                self.advance_plan_or_select(now, ctx);
                self.maybe_tilt_after_pounce_miss(prev, now, ctx);
            }
            StepOutcome::Failed => {
                if self.runner.active.on_fail == StepFail::Abort {
                    self.runner.plan.clear();
                }
                self.advance_plan_or_select(now, ctx);
            }
        }
        out
    }

    /// `Pounce` 扑空退回 `Idle` 后，非隐私捂眼且非全屏静默时触发一次歪头微动作。
    fn maybe_tilt_after_pounce_miss(&mut self, prev: Behavior, now: MonoMs, ctx: &Context) {
        if prev == Behavior::Pounce
            && self.current == Behavior::Idle
            && self.last_embarrassed_at == Some(now)
            && !ctx.perception.password_focus
            && !ctx.perception.has_fullscreen()
        {
            let _ = self.force_micro(MicroId::HeadTilt, None);
        }
    }

    /// 按连续待机时长与最近一拍安静策略计算 `Idle` 身体形态（`Stand → Sit → Lie`）。
    fn idle_body_mode(&self, now: MonoMs) -> BodyMode {
        let t = self.runner.active.elapsed_ms(now) as f32 / 1000.0;
        let lie_after = if self.last_ambient_quiet {
            IDLE_LIE_QUIET_SECS
        } else {
            IDLE_LIE_AFTER_SECS
        };
        if t > lie_after {
            BodyMode::Lie
        } else if t > IDLE_SIT_AFTER_SECS {
            BodyMode::Sit
        } else {
            BodyMode::Stand
        }
    }

    /// 此刻的身体形态。待机按 `Stand → Sit (5s) → Lie (120s / 安静模式 45s)` 演变，与 `pose` 里的画法一致。
    pub fn body_mode(&self, now: MonoMs) -> BodyMode {
        match self.current {
            Behavior::Sleep => BodyMode::Lie,
            Behavior::Watch
            | Behavior::Type
            | Behavior::Groom
            | Behavior::Yawn
            | Behavior::Knead => BodyMode::Sit,
            Behavior::Idle => self.idle_body_mode(now),
            _ => BodyMode::Stand,
        }
    }

    /// 此刻头在屏幕上的位置，物理像素。
    pub fn head_center(&self, now: MonoMs, ctx: &Context) -> Point {
        let head = self.body_mode(now).head_center();
        Point::new(head_x(ctx, self.facing_left, head), head_y(ctx, head))
    }

    pub fn pose(&self, now: MonoMs, base: &Pose) -> Pose {
        let t = self.runner.active.elapsed_ms(now) as f32 / 1000.0;
        let mut pose = *base;
        if self.has_heading() {
            pose.flip = self.facing_left;
        }
        pose.paw_lift = [0.0; 2];
        pose.prop = Prop::None;
        match self.current {
            Behavior::Idle => {
                pose.mode = self.idle_body_mode(now);
                let breathe = (t * 1.4).sin();
                pose.spine_arch = 0.04 * breathe;
                pose.tail_wag = (t * 1.5).sin() * 14.0 + (t * 0.6).cos() * 4.0;
                pose.tail_lift = 4.0 * (t * 0.9).sin();
                pose.pupil_scale = 1.0;
            }
            _ => self.apply_active_pose(t, &mut pose),
        }
        self.micros.apply(&mut pose);
        self.dizzy.apply_pose(&mut pose, !self.is_physical());
        pose
    }

    /// `Groom` 在自主候选池中的综合权重系数（`roll_ambient` 与 `ambient_pool_status` 共用）。
    pub(super) fn groom_weight_factor(&self, now: MonoMs, ctx: &Context) -> f32 {
        let variety = if ctx.use_fixed_action_weights {
            1.0
        } else {
            self.variety_factor(Behavior::Groom, now)
        };
        let boost = if self.recent_embarrassed(now) {
            EMBARRASS_GROOM_BOOST
        } else {
            1.0
        };
        variety * boost
    }
}
