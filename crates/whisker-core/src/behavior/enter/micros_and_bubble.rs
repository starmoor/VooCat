//! 微动作双槽推进、扑击负载准备、风味台词门控与气泡管理。

use crate::{mind::FlavorReason, perceive::Presence};

use super::{
    super::state::{PouncePhase, PounceState},
    *,
};

impl BehaviorState {
    /// 推进双槽位微动作，并在 `scruff_struggle` 触发时标记 `Held::struggled`。
    pub(in crate::behavior) fn tick_micros(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        policy: AmbientPolicy,
    ) {
        if self.dizzy.is_active() {
            return;
        }
        let host = self.current;
        let host_elapsed = self.runner.active.elapsed_ms(now);
        let recent_pet = modulate::within_ms(self.last_pet_at, now, modulate::VARIETY_WINDOW_MS);
        let near_window_ledge = is_near_window_ledge(ctx, self.facing_left);
        self.micros.set_drag_shake(self.drag_shake_intensity());
        let tick = self.micros.tick(
            &micro::MicroContext {
                host,
                host_elapsed_ms: host_elapsed,
                now,
                dt_ms: dt_clamped,
                policy,
                personality: &ctx.personality,
                needs: &ctx.needs,
                age_months: ctx.age_months,
                activity: ctx.perception.activity as f32,
                recent_pet_60s: recent_pet,
                near_window_ledge,
                affect: ctx.affect,
            },
            &mut self.runner.cooldowns,
        );
        #[cfg(test)]
        {
            if let Some(id) = tick.triggered_detail {
                self.stats.record_micro(id);
            }
            if let Some(id) = tick.triggered_expressive {
                self.stats.record_micro(id);
            }
        }
        if tick.triggered_expressive == Some(MicroId::ScruffStruggle)
            && let ActionPayload::Held { struggled } = &mut self.runner.active.payload
        {
            *struggled = true;
        }
        if let Some(cue) = tick
            .triggered_expressive
            .and_then(|id| id.spec().speech)
            .or_else(|| tick.triggered_detail.and_then(|id| id.spec().speech))
        {
            self.pending_flavor = Some((host, cue));
        }
    }

    /// `SpeechGate`：`Flavor` 发射闸门（无气泡、主人在场、非睡觉、非安静、过同类与全局冷却并命中概率）。
    pub fn try_flavor(
        &mut self,
        cue: SpeechCue,
        now: MonoMs,
        presence: Presence,
        quiet: bool,
    ) -> Option<FlavorReason> {
        if quiet
            || !matches!(presence, Presence::Active | Presence::Idle)
            || self.current == Behavior::Sleep
            || self.bubble.as_ref().is_some_and(|b| b.is_active(now))
            || !self.runner.cooldowns.is_flavor_ready(cue.reason, now)
        {
            return None;
        }
        let chance = if cue.chance.is_finite() {
            cue.chance.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if chance <= 0.0 || self.next_unit_f64() >= f64::from(chance) {
            return None;
        }
        self.runner
            .cooldowns
            .mark_flavor_spoken(cue.reason, now, cue.cooldown_ms);
        #[cfg(test)]
        self.stats.record_flavor(cue.reason);
        Some(cue.reason)
    }

    /// 构造 `Behavior::Pounce` 物理负载：面向光标或当前朝向，夹紧至当前平台安全带与非障碍区间，按 `FALL_G` 起跳。
    pub(super) fn prepare_pounce_state(&mut self, ctx: &Context) -> PounceState {
        self.prepare_pounce_state_toward(ctx, None)
    }

    /// 构造面向指定目标（如激光红点）或光标的 `Behavior::Pounce` 物理负载，严格钳制在当前支撑平台安全带与工作区内。
    pub(super) fn prepare_pounce_state_toward(
        &mut self,
        ctx: &Context,
        target: Option<Point>,
    ) -> PounceState {
        const POUNCE_LAUNCH_VY: f32 = -340.0;
        const POUNCE_MIN_LEAP: f32 = 95.0;
        const POUNCE_DEFAULT_LEAP: f32 = 135.0;
        const POUNCE_MAX_LEAP: f32 = 185.0;
        const POUNCE_LASER_MAX_LEAP: f32 = 220.0;

        let s = safe_scale(ctx.scale);
        let here = Point::new(ctx.window.x, ctx.window.y);
        let work_min_x = ctx.work.x;
        let work_max_x = ctx
            .work
            .right()
            .saturating_sub(ctx.window.w.max(0))
            .max(work_min_x);
        let work_floor_y = floor_y(&ctx.work, &ctx.window);

        let (raw_min_x, raw_max_x, raw_ground_y) = grounded_bounds(ctx);
        let min_x = raw_min_x.clamp(work_min_x, work_max_x);
        let max_x = raw_max_x.max(raw_min_x).clamp(min_x, work_max_x);
        let ground_y = raw_ground_y.clamp(ctx.work.y, work_floor_y);
        let start_x = here.x.clamp(min_x, max_x);
        let start_y = here.y.clamp(ctx.work.y, ground_y);

        let raw_target_x = if let Some(dot) = target {
            let center_x = start_x.saturating_add(ctx.window.w.max(1) / 2);
            let center_delta = i64::from(dot.x) - i64::from(center_x);
            if center_delta != 0 {
                self.facing_left = center_delta < 0;
            }
            let paw_dx = if self.facing_left {
                ctx.window.w.max(1) / 4
            } else {
                (ctx.window.w.max(1) * 3) / 4
            };
            let desired_x = dot.x.saturating_sub(paw_dx);
            let delta = i64::from(desired_x) - i64::from(start_x);
            let max_leap = POUNCE_LASER_MAX_LEAP * s;
            let clamped_delta = (delta as f32).clamp(-max_leap, max_leap);
            start_x.saturating_add(clamped_delta.round() as i32)
        } else if let Some(cursor) = ctx.perception.cursor {
            let desired_x = cursor.x.saturating_sub((HEAD_CENTER.0 * s) as i32);
            let delta = i64::from(desired_x) - i64::from(start_x);
            if delta != 0 {
                self.facing_left = delta < 0;
            }
            let dir = if self.facing_left { -1.0_f32 } else { 1.0_f32 };
            let leap =
                (delta.unsigned_abs() as f32).clamp(POUNCE_MIN_LEAP * s, POUNCE_MAX_LEAP * s);
            start_x.saturating_add((dir * leap).round() as i32)
        } else {
            let dir = if self.facing_left { -1.0_f32 } else { 1.0_f32 };
            start_x.saturating_add((dir * POUNCE_DEFAULT_LEAP * s).round() as i32)
        };

        let bounded_x = raw_target_x.clamp(min_x, max_x);
        let (obs_target_x, _) = obstacle::clamp_floor_chase_x(start_x, bounded_x, ctx);
        let safe_target_x = if bounded_x >= start_x {
            obs_target_x.clamp(start_x, bounded_x)
        } else {
            obs_target_x.clamp(bounded_x, start_x)
        };
        let (safe_min_x, safe_max_x) = if safe_target_x >= start_x {
            (min_x, safe_target_x)
        } else {
            (safe_target_x, max_x)
        };

        let vy0 = POUNCE_LAUNCH_VY * s;
        let vy = if vy0.is_finite() {
            vy0
        } else {
            POUNCE_LAUNCH_VY
        };
        let t_air = (2.0 * (-vy) / (FALL_G * s)).max(0.20);
        let dx = (i64::from(safe_target_x) - i64::from(start_x)) as f32;
        let raw_vx = if t_air.is_finite() && t_air > 0.0 {
            dx / t_air
        } else {
            0.0
        };
        let vx = if raw_vx.is_finite() && raw_vx != 0.0 {
            raw_vx
        } else {
            0.0
        };
        let surface = ctx.support.unwrap_or_else(|| ctx.terrain.work_floor().id);

        PounceState {
            phase: PouncePhase::Anticipation,
            phase_ms: 0,
            x: start_x as f32,
            y: start_y as f32,
            vx,
            vy,
            min_x: safe_min_x,
            max_x: safe_max_x,
            ground_y,
            surface,
            impact: 0.0,
            target,
            hit: None,
        }
    }

    /// 由激光逗猫状态机发起面向红点坐标的定向扑击；物理强制态或已在扑击中返回 `false`。
    pub fn request_laser_pounce(&mut self, target: Point, now: MonoMs, ctx: &Context) -> bool {
        if self.is_physical() || self.current == Behavior::Pounce {
            return false;
        }
        let state = self.prepare_pounce_state_toward(ctx, Some(target));
        self.runner.plan.clear();
        self.enter_step(
            PlanStep {
                behavior: Behavior::Pounce,
                payload: ActionPayload::Pounce(state),
                on_fail: StepFail::Abort,
            },
            now,
            ctx,
        );
        self.current == Behavior::Pounce
    }

    /// 说一句话（默认 `Passive`），`ms` 毫秒后自己收起。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.say_with_kind(text, SpeechKind::Passive, now, ms);
    }

    /// 按指定交互档位说一句话；`AckRequired` 常驻不自动过期。
    pub fn say_with_kind(
        &mut self,
        text: impl Into<String>,
        kind: SpeechKind,
        now: MonoMs,
        ms: u64,
    ) {
        self.say_with_kind_and_reminder(text, kind, now, ms, None);
    }

    /// 说一条绑定提醒 ID 的常驻确认气泡。
    pub fn say_reminder(&mut self, id: impl Into<String>, text: impl Into<String>, now: MonoMs) {
        self.say_with_kind_and_reminder(text, SpeechKind::AckRequired, now, 0, Some(id.into()));
    }

    fn say_with_kind_and_reminder(
        &mut self,
        text: impl Into<String>,
        kind: SpeechKind,
        now: MonoMs,
        ms: u64,
        reminder_id: Option<String>,
    ) {
        let until = (kind != SpeechKind::AckRequired).then(|| MonoMs(now.0.saturating_add(ms)));
        self.bubble = Some(Bubble {
            text: text.into(),
            until,
            kind,
            reminder_id,
        });
    }

    /// 立即收起当前气泡。
    pub fn dismiss_bubble(&mut self) {
        self.bubble = None;
    }

    /// 此刻该显示的话。过期的顺手清掉。
    pub fn bubble(&mut self, now: MonoMs) -> Option<&str> {
        if self.bubble.as_ref().is_some_and(|b| !b.is_active(now)) {
            self.bubble = None;
        }
        self.bubble.as_ref().map(|b| b.text.as_str())
    }

    /// 是否正处于扑空或高落差落地后的尴尬理毛短窗（10 秒内）。
    pub(in crate::behavior) fn recent_embarrassed(&self, now: MonoMs) -> bool {
        modulate::within_ms(self.last_embarrassed_at, now, EMBARRASS_GROOM_WINDOW_MS)
    }

    pub(in crate::behavior) fn roll_groom_style_at(&mut self, now: MonoMs) -> GroomStyle {
        if self.recent_embarrassed(now) || self.next_rand() % 100 < 55 {
            GroomStyle::FacePaw
        } else {
            GroomStyle::HindLeg
        }
    }
}
