//! `World::handle` 的观察节拍、菜单与开箱启动事件处理器。

use super::super::*;

impl World {
    pub(super) fn handle_observe(
        &mut self,
        now: UnixMs,
        mono: MonoMs,
        idle_ms: u64,
        offset_secs: i32,
    ) -> Vec<Effect> {
        self.last_now = Some(now);
        self.bump_mono(mono);
        let (obs_day, obs_local) = local_parts(now, offset_secs);
        self.bio_phase2.note_clock(obs_day, obs_local);
        self.sync_pedometer_day(obs_day);
        self.sync_water_bowl_day(obs_day);
        let dt = self
            .last_observe
            .map(|last| mono.0.saturating_sub(last.0))
            .unwrap_or(0)
            .min(5000);
        if self.last_observe.is_none_or(|prev| mono >= prev) {
            self.last_observe = Some(mono);
        }
        self.cover.tick(mono);
        self.sync_password_cover(mono);
        self.perception.tick(mono, now, idle_ms, &mut self.signals);
        if self.onboard.is_some() || self.depart.is_some() {
            self.seen = self.signals.len();
            return self.usage_effects();
        }
        // 睡觉时按睡觉的速率演化数值。
        let body = if self.behavior.current == Behavior::Sleep {
            BodyState::Sleeping
        } else {
            BodyState::Awake
        };
        self.step_bio_metabolism(body, dt);
        self.age_months = crate::stats::advance_age(self.age_months, dt);
        let mut effects = self.usage_effects();
        if self.perception.presence == crate::perceive::Presence::Active && dt > 0 {
            effects.extend(self.record_circadian_activity(
                obs_day,
                obs_local,
                dt as f32 / 60_000.0,
            ));
            effects.extend(self.advance_daily_company(obs_day, dt, mono));
        }
        effects.extend(self.maybe_self_care(mono));
        let (action_fx, flavor_cue) = self.step_actions(mono);
        effects.extend(action_fx);
        self.sync_facing();
        // 捂眼期间与番茄钟专注静默态保持安静，不发随机搭话也不打断。
        if !self.cover.is_active()
            && !self.perception.password_focus
            && !self.pomodoro.is_quiet_focus()
        {
            // 心思看一遍这一拍攒下的信号与时间，要说话就把猫叫醒。只给它没看过的那一段：
            // 没人取信号时连来两拍现状事件，同一个信号不会被回答两遍。
            let (day, local) = local_parts(now, offset_secs);
            let mind_ctx = MindContext {
                now,
                day,
                local,
                presence: self.perception.presence,
                needs: self.stats.needs(),
            };
            if let Some(say) = self.mind.observe(&mind_ctx, &self.signals[self.seen..]) {
                self.wake_behavior(mono);
                if let Some(action) = say.with {
                    let (_, bio_fx) = self.apply_bio_action(action, mono);
                    effects.extend(bio_fx);
                    self.behavior.note_action(action, mono);
                    self.apply_care_reaction(action, mono);
                } else {
                    self.apply_greeting_action(&say.reason, mono);
                }
                // 手动提醒的文字是主人写的，先照说。别的话内核不带，运行时拿着意图去问 mod 的 speech 钩子，
                // 配了大模型时再由大模型接话。
                if !say.text.is_empty()
                    && !matches!(
                        self.speech_bubble(mono),
                        Some((_, crate::behavior::SpeechKind::AckRequired))
                    )
                {
                    if let Reason::Reminder { id } = &say.reason {
                        self.say_reminder(id.clone(), say.text.clone(), mono);
                    } else {
                        self.say_with_kind(
                            say.text.clone(),
                            crate::behavior::SpeechKind::Passive,
                            mono,
                            say.ms,
                        );
                    }
                }
                let _ = self.behavior.take_flavor_cue();
                let mind_sound = match say.reason {
                    Reason::Reminder { .. } | Reason::Water | Reason::WorkStreak { .. } => {
                        Some((SoundCue::Chime, 0.75))
                    }
                    Reason::Morning
                    | Reason::Returned { .. }
                    | Reason::Resumed { .. }
                    | Reason::Hungry
                    | Reason::Thirsty => Some((SoundCue::Meow, 0.70)),
                    _ => None,
                };
                if let Some((cue, gain)) = mind_sound
                    && let Some(snd) = self.try_emit_sound(cue, gain, mono)
                {
                    effects.push(snd);
                }
                effects.push(Effect::Speak {
                    text: say.text,
                    ms: say.ms,
                    reason: say.reason,
                });
            } else if let Some(cue) = flavor_cue
                && let Some(speak) = self.try_emit_flavor(cue, mono)
            {
                effects.push(speak);
            }
        }
        self.sync_external_gaze();
        self.seen = self.signals.len();
        effects
    }

    /// 问候类说话意图不带照顾动作时附带一次克制的短动作反应（受物理态、静默（全屏或会议）、隐私与失撑门控保护）。
    fn apply_greeting_action(&mut self, reason: &Reason, mono: MonoMs) {
        if self.onboard.is_some()
            || self.depart.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.perception.is_quiet()
            || self.behavior.is_physical()
            || self.support_lost.is_some()
        {
            return;
        }
        match reason {
            Reason::Morning | Reason::Resumed { .. } => {
                // 仅在待机或注视时伴随打哈欠，避免正在睡前打哈欠时排队连打两次。
                if matches!(self.behavior.current, Behavior::Idle | Behavior::Watch) {
                    let prev = self.behavior.current;
                    self.perform_behavior(Behavior::Yawn, mono);
                    if self.behavior.current != prev {
                        self.current_rig = None;
                    }
                }
            }
            Reason::Returned { .. } => {
                if self
                    .behavior
                    .force_micro(crate::behavior::MicroId::SlowBlink, None)
                    .is_ok()
                {
                    self.current_rig = None;
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_menu(&mut self, item: usize, now: MonoMs) -> Vec<Effect> {
        self.bump_mono(now);
        if item == MENU_DEBUG {
            return vec![Effect::ShowDebug];
        }
        if item == MENU_REPLAY_ONBOARD {
            if self.onboard.as_ref().is_some_and(|ob| !ob.is_replay()) {
                return vec![];
            }
            return vec![Effect::ReplayOnboard];
        }
        if item == MENU_SETTINGS {
            return vec![Effect::ShowSettings];
        }
        if item == MENU_QUIT {
            return self.request_quit("menu", now);
        }
        if self.depart.is_some() || self.onboard.is_some() {
            return vec![];
        }
        if let Some(action) = MENU_ACTIONS.get(item).copied() {
            self.note_owner_interaction(now, matches!(action, Action::Eat | Action::Snack));
            if self.cover.is_active() || self.perception.password_focus {
                let (accepted, _) = self.apply_bio_action(action, now);
                if accepted {
                    self.behavior.note_action(action, now);
                }
                self.sync_password_cover(now);
                return vec![];
            }
            let (accepted, bio_fx) = self.apply_bio_action(action, now);
            if !accepted {
                return bio_fx;
            }
            // 被摸被喂的时候猫可能在睡，先叫醒再说；用事件带来的时刻避免气泡立刻过期。
            self.wake_behavior(now);
            self.behavior.note_action(action, now);
            let mut effects = Vec::with_capacity(bio_fx.len() + 2);
            effects.push(self.react(action));
            effects.extend(bio_fx);
            effects.extend(self.sample_circadian_on_interaction());
            self.apply_care_reaction(action, now);
            let (cue, gain) = match action {
                Action::Pet => (SoundCue::Purr, 0.70),
                Action::Play => (SoundCue::Chirp, 0.70),
                Action::Eat | Action::Drink | Action::Snack => (SoundCue::Meow, 0.65),
                Action::Stretch => (SoundCue::Yawn, 0.55),
            };
            if let Some(snd) = self.try_emit_sound(cue, gain, now) {
                effects.push(snd);
            }
            return effects;
        }
        vec![]
    }

    pub(super) fn handle_onboard_start(
        &mut self,
        act: crate::onboard::OnboardAct,
        replay: bool,
        name: String,
        now: MonoMs,
    ) -> Vec<Effect> {
        self.bump_mono(now);
        let was_held = self.behavior.is_held();
        self.behavior.cancel_occlusion_in_place(now);
        self.behavior.cancel_physical(now);
        self.clear_support();
        self.terrain_recheck = false;
        self.behavior.clear_recent_surfaces();
        let area = self.area();
        let size = self.size;
        let note = crate::onboard::format_shipping_note(self.breed, self.age_months);
        let (st, pos) = OnboardState::new(act, replay, name, note, area, size, now);
        self.pos = self.clamped(pos);
        self.reset_motion();
        self.onboard = Some(st);
        self.apply_onboard_act_affect(act);
        self.last_tick_at = None;
        self.behavior.reset_clock();
        self.stage_prop.clear();
        self.rig_blender.reset();
        self.current_rig = None;
        let mut effects = Vec::with_capacity(2);
        if was_held {
            effects.push(Effect::CaptureMouse { on: false });
        }
        effects.push(Effect::MoveWindow { pos: self.pos });
        effects
    }
}
