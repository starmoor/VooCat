//! 行为状态机的状态进入、微动作推进与待门控风味台词触发。

use crate::{mind::FlavorReason, perceive::Presence};

use super::{
    state::{PouncePhase, PounceState},
    *,
};

const GROOM_CUE: SpeechCue = SpeechCue {
    reason: FlavorReason::Groom,
    chance: 0.12,
    cooldown_ms: 180_000,
};
const YAWN_CUE: SpeechCue = SpeechCue {
    reason: FlavorReason::Yawn,
    chance: 0.12,
    cooldown_ms: 180_000,
};

/// 站在 `WindowTop` 上触发窗边微动作的距安全边最大距离（逻辑像素）。
pub(super) const LEDGE_MICRO_MARGIN_PX: f32 = 16.0;

/// 判断当前是否站在 `WindowTop` 平台、脚底距某一侧安全边 `<= 16px * scale` 且猫正面向该悬空侧。
pub(super) fn is_near_window_ledge(ctx: &Context, facing_left: bool) -> bool {
    let Some(cur) = try_current_platform(ctx) else {
        return false;
    };
    if cur.id.is_work_floor() {
        return false;
    }
    let foot_x = crate::terrain::win_to_foot(
        Point::new(ctx.window.x, ctx.window.y),
        &ctx.window,
        ctx.scale,
    )
    .x;
    if !cur.contains_x(foot_x) {
        return false;
    }
    let margin = crate::terrain::scale_px(LEDGE_MICRO_MARGIN_PX, ctx.scale);
    let near_left = foot_x.saturating_sub(cur.safe_l) <= margin;
    let near_right = cur.safe_r.saturating_sub(foot_x) <= margin;
    (near_left && facing_left) || (near_right && !facing_left)
}

impl BehaviorState {
    pub(super) fn enter_idle(&mut self, now: MonoMs) {
        self.record_peek_exit_if_needed();
        self.peek_roll = None;
        if !self.window_pass.as_ref().is_some_and(|p| p.inside) {
            self.window_pass = None;
        }
        let preserve_wander = matches!(
            self.current,
            Behavior::Groom | Behavior::Yawn | Behavior::Stretch | Behavior::Knead
        );
        let idle_wait = if matches!(self.current, Behavior::Pounce | Behavior::Drop)
            && self.recent_embarrassed(now)
            && self.runner.cooldowns.is_action_ready(Behavior::Groom, now)
        {
            1_000 + self.next_rand() % 2_000
        } else {
            IDLE_MIN_MS + self.next_rand() % IDLE_MAX_EXTRA_MS
        };
        #[cfg(test)]
        let prev = self.current;
        let deadline = MonoMs(now.0.saturating_add(idle_wait));
        self.runner.active = ActiveAction::idle(now, deadline);
        self.current = Behavior::Idle;
        #[cfg(test)]
        self.stats.record_behavior(prev, Behavior::Idle);
        self.pending_flavor = None;
        self.micros.sync_host(Behavior::Idle);
        if !preserve_wander {
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
        }
    }

    pub(super) fn enter_step(&mut self, mut step: PlanStep, now: MonoMs, ctx: &Context) {
        let next = step.behavior;
        if next == Behavior::Idle {
            self.enter_idle(now);
            return;
        }
        if next != Behavior::Peek {
            self.record_peek_exit_if_needed();
        }
        let preserve_pass = (self.current == Behavior::Walk
            && matches!(
                step.payload,
                ActionPayload::Walk {
                    purpose: WalkPurpose::Wander | WalkPurpose::Nest,
                    ..
                }
            ))
            || (pass::allows_sheltered_pass(next)
                && !matches!(
                    step.payload,
                    ActionPayload::Walk {
                        purpose: WalkPurpose::JumpApproach | WalkPurpose::PeekApproach,
                        ..
                    }
                )
                && self.window_pass.as_ref().is_some_and(|p| p.inside));
        if !preserve_pass {
            self.window_pass = None;
        }
        if !matches!(
            next,
            Behavior::Groom | Behavior::Yawn | Behavior::Stretch | Behavior::Knead
        ) {
            self.wander_idle_ms = 0;
        }
        if matches!(next, Behavior::Sleep | Behavior::Jump | Behavior::Peek) {
            self.dizzy.clear();
        }
        self.runner.last_non_idle = Some((next, now));
        self.pending_flavor = None;

        let deadline = match next {
            Behavior::Sleep => {
                let r = self.next_rand();
                self.sleep_budget_ms =
                    modulate::roll_sleep_budget_ms(r, ctx.needs.fatigue, self.day_phase());
                self.awake_ms = 0;
                // 仅在地面入睡时更新窝；站在窗顶原地补觉不覆写 `self.nest`（见 TERRAIN_AND_JUMP.md §5.4）。
                if ctx.support.is_none_or(|s| s.is_work_floor()) {
                    self.nest = Point::new(ctx.window.x, ctx.window.y);
                }
                self.awake_budget_ms =
                    AWAKE_BUDGET_MS / 2 + self.next_rand() % (AWAKE_BUDGET_MS / 2);
                self.interest = 0.0;
                self.near_cursor_ms = 0;
                Some(MonoMs(now.0.saturating_add(SLEEP_MIN_MS)))
            }
            Behavior::ChaseCursor | Behavior::ChasePeer => {
                Some(MonoMs(now.0.saturating_add(CHASE_PATIENCE_MS)))
            }
            Behavior::Pounce => {
                // 扑过了这一轮就结束，想再追得重新看上它。
                self.interest = 0.0;
                self.near_cursor_ms = 0;
                if !matches!(step.payload, ActionPayload::Pounce(_)) {
                    step.payload = ActionPayload::Pounce(self.prepare_pounce_state(ctx));
                }
                // 正常 60fps 约 800ms 完成（260ms 蓄力 + ~378ms 重力腾空 + 160ms 落地缓冲）；
                // 留 900ms 兜底截止，兼顾单测跨步推进。
                Some(MonoMs(now.0.saturating_add(POUNCE_MS + 100)))
            }
            Behavior::Watch => Some(MonoMs(now.0.saturating_add(WATCH_MAX_MS))),
            Behavior::Type => {
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Type, now, TYPE_COOLDOWN_MS);
                Some(MonoMs(now.0.saturating_add(TYPE_MS)))
            }
            Behavior::Stretch => Some(MonoMs(now.0.saturating_add(STRETCH_MS))),
            Behavior::Greet => Some(MonoMs(now.0.saturating_add(PEER_GREET_MS))),
            Behavior::Nuzzle => Some(MonoMs(now.0.saturating_add(PEER_NUZZLE_MS))),
            Behavior::Groom => {
                if !matches!(step.payload, ActionPayload::Groom { .. }) {
                    step.payload = ActionPayload::Groom {
                        style: self.roll_groom_style_at(now),
                    };
                }
                self.last_embarrassed_at = None;
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Groom, now, GROOM_COOLDOWN_MS);
                self.pending_flavor = Some((Behavior::Groom, GROOM_CUE));
                let dur = GROOM_MIN_MS + self.next_rand() % GROOM_MAX_EXTRA_MS;
                Some(MonoMs(now.0.saturating_add(dur)))
            }
            Behavior::Yawn => {
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Yawn, now, YAWN_COOLDOWN_MS);
                self.pending_flavor = Some((Behavior::Yawn, YAWN_CUE));
                Some(MonoMs(now.0.saturating_add(YAWN_MS)))
            }
            Behavior::Knead => {
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Knead, now, KNEAD_COOLDOWN_MS);
                let dur = KNEAD_MIN_MS + self.next_rand() % KNEAD_MAX_EXTRA_MS;
                Some(MonoMs(now.0.saturating_add(dur)))
            }
            Behavior::Held => {
                if !matches!(step.payload, ActionPayload::Held { .. }) {
                    step.payload = ActionPayload::Held { struggled: false };
                }
                None
            }
            Behavior::Drop => None,
            Behavior::Jump => {
                let ok = if let ActionPayload::Jump(ref mut j) = step.payload {
                    self.prepare_jump_state(j, ctx)
                } else {
                    false
                };
                if !ok {
                    if step.on_fail == StepFail::Abort {
                        self.runner.plan.clear();
                    }
                    self.enter_idle(now);
                    return;
                }
                None
            }
            Behavior::Peek => {
                let ok = if let ActionPayload::Peek(ref mut p) = step.payload {
                    self.prepare_peek_state(p, now, ctx)
                } else {
                    false
                };
                if !ok {
                    if step.on_fail == StepFail::Abort {
                        self.runner.plan.clear();
                    }
                    self.enter_idle(now);
                    return;
                }
                self.peek_roll = None;
                None
            }
            Behavior::Walk => {
                self.peek_roll = None;
                let here = Point::new(ctx.window.x, ctx.window.y);
                let to = match step.payload {
                    ActionPayload::Walk { target, .. } => target,
                    _ => here,
                };
                if to.x != here.x {
                    self.facing_left = to.x < here.x;
                }
                let dx = (i64::from(to.x) - i64::from(here.x)).abs();
                let dy = (i64::from(to.y) - i64::from(here.y)).abs();
                let dist = (dx + dy) as f64;
                let speed = f64::from(WALK_SPEED) * f64::from(safe_scale(ctx.scale));
                let ms = (dist / speed * 1000.0).clamp(0.0, u64::MAX as f64) as u64;
                Some(MonoMs(now.0.saturating_add(ms).saturating_add(3000)))
            }
            Behavior::Idle => unreachable!("handled above"),
        };

        #[cfg(test)]
        let prev = self.current;
        self.runner.active = ActiveAction {
            behavior: next,
            started: Some(now),
            deadline,
            phase: 0.0,
            on_fail: step.on_fail,
            payload: step.payload,
        };
        self.current = next;
        #[cfg(test)]
        self.stats.record_behavior(prev, next);
        self.micros.sync_host(next);
    }

    /// 推进双槽位微动作，并在 `scruff_struggle` 触发时标记 `Held::struggled`。
    pub(super) fn tick_micros(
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
    pub(super) fn recent_embarrassed(&self, now: MonoMs) -> bool {
        modulate::within_ms(self.last_embarrassed_at, now, EMBARRASS_GROOM_WINDOW_MS)
    }

    pub(super) fn roll_groom_style_at(&mut self, now: MonoMs) -> GroomStyle {
        if self.recent_embarrassed(now) || self.next_rand() % 100 < 55 {
            GroomStyle::FacePaw
        } else {
            GroomStyle::HindLeg
        }
    }
}
