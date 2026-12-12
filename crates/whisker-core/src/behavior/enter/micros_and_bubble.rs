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
        const POUNCE_LAUNCH_VY: f32 = -340.0;
        const POUNCE_MIN_LEAP: f32 = 95.0;
        const POUNCE_DEFAULT_LEAP: f32 = 135.0;
        const POUNCE_MAX_LEAP: f32 = 185.0;

        let s = safe_scale(ctx.scale);
        let here = Point::new(ctx.window.x, ctx.window.y);
        let (min_x, max_x, ground_y) = grounded_bounds(ctx);

        let raw_target_x = if let Some(cursor) = ctx.perception.cursor {
            let desired_x = cursor.x.saturating_sub((HEAD_CENTER.0 * s) as i32);
            let delta = desired_x - here.x;
            let dir = if delta != 0 {
                self.facing_left = delta < 0;
                if delta < 0 { -1.0 } else { 1.0 }
            } else if self.facing_left {
                -1.0
            } else {
                1.0
            };
            let leap = (delta.abs() as f32).clamp(POUNCE_MIN_LEAP * s, POUNCE_MAX_LEAP * s);
            here.x.saturating_add((dir * leap).round() as i32)
        } else {
            let dir = if self.facing_left { -1.0 } else { 1.0 };
            here.x
                .saturating_add((dir * POUNCE_DEFAULT_LEAP * s).round() as i32)
        };

        let bounded_x = raw_target_x.clamp(min_x, max_x);
        let (safe_target_x, _) = obstacle::clamp_floor_chase_x(here.x, bounded_x, ctx);
        let (safe_min_x, safe_max_x) = if safe_target_x >= here.x {
            (min_x, max_x.min(safe_target_x.max(here.x)))
        } else {
            (min_x.max(safe_target_x.min(here.x)), max_x)
        };

        let vy0 = POUNCE_LAUNCH_VY * s;
        let t_air = (2.0 * (-vy0) / (FALL_G * s)).max(0.20);
        let vx = (safe_target_x - here.x) as f32 / t_air;
        let surface = ctx.support.unwrap_or_else(|| ctx.terrain.work_floor().id);

        PounceState {
            phase: PouncePhase::Anticipation,
            phase_ms: 0,
            x: here.x as f32,
            y: here.y.min(ground_y) as f32,
            vx,
            vy: vy0,
            min_x: safe_min_x.min(safe_max_x),
            max_x: safe_max_x.max(safe_min_x),
            ground_y,
            surface,
            impact: 0.0,
        }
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
        let until = (kind != SpeechKind::AckRequired).then(|| MonoMs(now.0.saturating_add(ms)));
        self.bubble = Some(Bubble {
            text: text.into(),
            until,
            kind,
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
