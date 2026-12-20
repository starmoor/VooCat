//! `World` 的动作单调步进、即时落盘与落地特效、风味台词门控及照顾变体触发辅助函数。

use super::super::*;

impl World {
    /// 完成即时落盘吸附：夹紧位置、发 `MoveWindow`、绑定支撑并按需产出 `dropped` 台词。
    pub(in super::super) fn finish_immediate_drop(
        &mut self,
        snap_pos: Point,
        landed: LandingEvent,
        now: Option<MonoMs>,
        effects: &mut Vec<Effect>,
    ) {
        let clamped = self.clamped(snap_pos);
        if clamped != self.pos {
            self.pos = clamped;
            effects.push(Effect::MoveWindow { pos: clamped });
        }
        let land_gain = (0.45 + 0.45 * landed.impact).clamp(0.35, 0.95);
        if let Some(t) = now
            && let Some(snd) = self.try_emit_sound(SoundCue::Land, land_gain, t)
        {
            effects.push(snd);
        }
        if let Some(cue) = self.on_landing(landed)
            && let Some(t) = now
            && let Some(speak) = self.try_emit_flavor(cue, t)
        {
            effects.push(speak);
        }
    }

    /// 绑定落地支撑面，触发独立的落地扬尘/临时地面特效（950ms）与骨骼回弹冲量；高处（>180 逻辑像素）或挣扎落地返回 `dropped` 台词提示。
    pub(in super::super) fn on_landing(&mut self, landed: LandingEvent) -> Option<SpeechCue> {
        self.support = Some(landed.surface);
        self.support_rect = self.terrain.window_rect_of(landed.surface);
        self.support_lost = None;
        self.platform_sway = 0.0;
        self.landing_fx_ms = Some(0);
        self.landing_impact = landed.impact;
        self.landing_fx_surface = if landed.surface.is_work_floor() {
            LandingSurface::Ground
        } else {
            LandingSurface::Window
        };
        if self.do_not_disturb && self.dnd_anchor_pending && landed.surface.is_work_floor() {
            let rect = self.rect();
            let foot = crate::terrain::win_to_foot(self.pos, &rect, self.scale);
            self.dnd_anchor = Some((self.terrain.area_idx(), foot.x));
            self.dnd_anchor_pending = false;
        }
        self.rig_blender
            .apply_impulse(0.0, 170.0 + 240.0 * landed.impact, 0.0);
        if landed.from_struggle
            || landed.drop_height_logical > crate::behavior::HIGH_DROP_LOGICAL_PX
        {
            Some(SpeechCue {
                reason: FlavorReason::Dropped,
                chance: 0.35,
                cooldown_ms: 120_000,
            })
        } else {
            None
        }
    }

    /// 经由 `SpeechGate` 校验并发出 `Flavor` 说话意图（开箱、捂眼、密码框聚焦或番茄钟专注静默期间恒为静默）。
    pub(in super::super) fn try_emit_flavor(
        &mut self,
        cue: SpeechCue,
        now: MonoMs,
    ) -> Option<Effect> {
        if self.onboard.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.pomodoro.is_quiet_focus()
        {
            return None;
        }
        let reason = self.behavior.try_flavor(
            cue,
            now,
            self.perception.presence,
            self.perception.is_quiet(),
        )?;
        Some(Effect::Speak {
            text: String::new(),
            ms: FLAVOR_SPEECH_MS,
            reason: Reason::Flavor(reason),
        })
    }

    /// 单一行为推进入口：同一 `mono` 下仅执行一次，避免 `Observe` 与 `Tick` 双倍步进。
    pub(in super::super) fn step_actions(
        &mut self,
        mono: MonoMs,
    ) -> (Vec<Effect>, Option<SpeechCue>) {
        let Some(dt) = self.behavior.advance_clock(mono) else {
            return (Vec::new(), None);
        };
        let carried = self.behavior.take_flavor_entry();
        self.move_nest_with_the_window();
        let prev_before_terrain = self.behavior.current;
        let mut effects = self.sync_area_and_terrain(false, mono);
        effects.extend(self.check_support_lost_drop(mono));
        if prev_before_terrain != Behavior::Drop && self.behavior.current == Behavior::Drop {
            self.sync_password_cover(mono);
            return (effects, None);
        }
        let rect = self.rect();
        let area = self.area();
        self.flush_peek_restore(&mut effects);
        let prev_behavior = self.behavior.current;
        let was_jump_flight = self.behavior.is_jump_in_flight();
        let was_pounce_flight = self.behavior.is_pounce_in_flight();
        let was_sneezing = self.behavior.is_sneezing();
        let prev_phase = self.behavior.active_phase();
        let cover_active = self.cover.is_active();
        let pwd_focus = self.perception.password_focus;
        let stationary_lock = self.has_stationary_activity_lock();
        self.behavior.set_live_cursor(self.cursor);
        self.behavior.set_stationary_activity_lock(stationary_lock);
        if stationary_lock {
            self.behavior.hold_stationary(mono);
        }
        let Some(out) = self.with_behavior(|behavior, ctx| {
            if cover_active || (pwd_focus && behavior.is_physical()) {
                behavior.clear_dizzy();
                if cover_active && !behavior.is_physical() {
                    behavior.refresh_sheltered_window_pass(ctx, true);
                }
                behavior
                    .is_physical()
                    .then(|| behavior.tick_physical(mono, dt, ctx))
            } else {
                Some(behavior.tick(mono, dt, ctx))
            }
        }) else {
            return (effects, None);
        };
        if let Some(mut pos) = out.move_to {
            if stationary_lock && !self.behavior.is_physical() {
                // 原地演出位移锁激活时强制锁定水平坐标，不允许自主漫步漂移。
                pos.x = self.pos.x;
            }
            let pos = clamp_point(pos, &area, &rect);
            if pos != self.pos {
                let prev = self.pos;
                self.pos = pos;
                self.record_pedometer_move(prev, pos);
                effects.push(Effect::MoveWindow { pos });
            }
        }
        self.flush_peek_restore(&mut effects);
        let mut flavor = self.behavior.take_flavor_cue().or_else(|| {
            carried.and_then(|(owner, cue)| (owner == self.behavior.current).then_some(cue))
        });
        if let Some(landed) = out.landed {
            if was_jump_flight && !landed.surface.is_work_floor() {
                self.record_pedometer_window_jump();
            }
            let land_gain = (0.45 + 0.45 * landed.impact).clamp(0.35, 0.95);
            if let Some(snd) = self.try_emit_sound(SoundCue::Land, land_gain, mono) {
                effects.push(snd);
            }
            flavor = self.on_landing(landed).or(flavor);
        } else if !self.behavior.requires_support() {
            self.clear_support();
        }
        if self.behavior.current == Behavior::Nuzzle && prev_behavior != Behavior::Nuzzle {
            self.stats.apply(Action::Pet);
            self.behavior.note_action(Action::Pet, mono);
        }
        let next_behavior = self.behavior.current;
        let sound_event = if !was_jump_flight && self.behavior.is_jump_in_flight() {
            Some((SoundCue::Jump, 0.75))
        } else if !was_pounce_flight && self.behavior.is_pounce_in_flight() {
            Some((SoundCue::Pounce, 0.85))
        } else if !was_sneezing && self.behavior.is_sneezing() {
            Some((SoundCue::Sneeze, 0.75))
        } else if prev_behavior != Behavior::Yawn && next_behavior == Behavior::Yawn {
            Some((SoundCue::Yawn, 0.65))
        } else if prev_behavior != Behavior::Greet && next_behavior == Behavior::Greet {
            Some((SoundCue::Chirp, 0.70))
        } else if prev_behavior != Behavior::Watch && next_behavior == Behavior::Watch {
            Some((SoundCue::Chirp, 0.55))
        } else if prev_behavior != Behavior::Nuzzle && next_behavior == Behavior::Nuzzle {
            Some((SoundCue::Purr, 0.65))
        } else if next_behavior == Behavior::Knead {
            Some((SoundCue::Purr, 0.55))
        } else if next_behavior == Behavior::Type {
            let next_phase = self.behavior.active_phase();
            let prev_step = (prev_phase / std::f32::consts::PI).floor();
            let next_step = (next_phase / std::f32::consts::PI).floor();
            (next_step != prev_step).then_some((SoundCue::KeyTap, 0.35))
        } else {
            None
        };
        if let Some((cue, gain)) = sound_event
            && let Some(snd) = self.try_emit_sound(cue, gain, mono)
        {
            effects.push(snd);
        }
        if (prev_behavior.suppresses_password_cover() || was_pounce_flight)
            && !self.behavior.suppresses_password_cover()
        {
            self.sync_password_cover(mono);
        }
        if self.cover.is_active() || self.perception.password_focus || self.onboard.is_some() {
            flavor = None;
        }
        (effects, flavor)
    }

    /// 瞬移、布局变更或切换开箱时清零速度与下落惯性，避免产生虚假冲量。
    pub(in super::super) fn reset_motion(&mut self) {
        self.prev_pos = self.pos;
        self.win_vel = [0.0, 0.0];
        self.win_accel = [0.0, 0.0];
        self.platform_sway = 0.0;
        self.behavior.zero_drop_velocity();
    }

    pub(in super::super) fn wake_behavior(&mut self, now: MonoMs) {
        self.with_behavior(|behavior, ctx| behavior.wake(now, ctx));
    }

    pub(in super::super) fn perform_behavior(&mut self, target: Behavior, now: MonoMs) {
        self.with_behavior(|behavior, ctx| behavior.perform(target, now, ctx));
    }

    /// 触发照顾互动动作对应的多变体行为/微动作反馈（受开箱、退场、捂眼、失撑宽限与物理态保护）。
    pub(in super::super) fn apply_care_reaction(&mut self, action: Action, now: MonoMs) {
        if self.onboard.is_some()
            || self.depart.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.behavior.is_physical()
            || self.support_lost.is_some()
        {
            return;
        }
        let reaction = care_reaction(action, now, self.affect, self.personality);
        self.with_behavior(|behavior, ctx| behavior.apply_care_reaction(reaction, now, ctx));
        self.current_rig = None;
    }

    #[cfg(test)]
    pub(crate) fn active_micro_ids(
        &self,
    ) -> (
        Option<crate::behavior::MicroId>,
        Option<crate::behavior::MicroId>,
    ) {
        self.behavior.active_micro_ids()
    }
}
