//! `World::handle` 除节拍与光标外其余输入事件的分发处理。

use super::*;

impl World {
    pub(super) fn handle_other(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { .. } | Event::Cursor { .. } => unreachable!("handled in World::handle"),
            Event::DragStart { .. } => {
                if self.depart.is_some() {
                    return vec![];
                }
                if self.onboard.is_some() {
                    let area = self.area();
                    let size = self.size;
                    let step = self
                        .onboard
                        .as_mut()
                        .map(|ob| ob.on_cat_click(area, size))
                        .unwrap_or_default();
                    let now = self.last_mono.unwrap_or(self.last_tick);
                    return self.apply_onboard_step(step, now);
                }
                self.behavior.start_drag(self.last_mono);
                self.stage_prop.interrupt();
                self.affect
                    .apply_impulse(crate::affect::AffectChannel::Fear, 0.12);
                self.clear_support();
                self.landing_fx_ms = None;
                // 状态与发出去的效果一起改，之后的光标事件与节拍才不会重复发同一条效果。
                self.click_through = false;
                vec![
                    Effect::CaptureMouse { on: true },
                    Effect::SetClickThrough { on: false },
                ]
            }
            Event::DragDelta { dx, dy } => {
                if !self.behavior.is_held() {
                    return vec![];
                }
                // 先饱和再加，越界的增量交给 clamped 夹，不在加法上溢出。
                self.pos = self.clamped(Point::new(
                    self.pos.x.saturating_add(dx),
                    self.pos.y.saturating_add(dy),
                ));
                self.sync_terrain_only(false, self.last_mono.unwrap_or_default());
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::DragEnd => {
                // 没在拖动就什么都不发，与 DragDelta 一致。运行时逢左键松开必发 DragEnd，
                // 不保证之前有 DragStart。
                if !self.behavior.is_held() {
                    return vec![];
                }
                // 不同步穿透：此刻手里的光标信息可能是拖动途中的旧值，
                // 下一次轮询带着新位置来时会重新同步，最多晚一个轮询间隔。
                self.sync_terrain_only(false, self.last_mono.unwrap_or_default());
                let rect = self.rect();
                let scale = safe_scale(self.scale);
                let mut effects = vec![Effect::CaptureMouse { on: false }];
                if self.do_not_disturb {
                    self.dnd_anchor_pending = true;
                }
                if let Some((snap_pos, landed)) = self.behavior.end_drag(
                    self.last_mono,
                    self.win_vel[1],
                    rect,
                    &self.terrain,
                    scale,
                ) {
                    self.finish_immediate_drop(snap_pos, landed, self.last_mono, &mut effects);
                }
                effects
            }
            Event::Layout {
                size,
                work,
                areas,
                head_offset,
                scale,
            } => {
                let was_on_window_top = self.support.is_some_and(|s| !s.is_work_floor());
                let was_in_flight = self.behavior.is_jump_in_flight();
                let had_support = self.support.is_some();
                self.scale = safe_scale(scale);
                self.size = Point::new(size.x.max(1), size.y.max(1));
                self.work = work;
                self.areas = if areas.is_empty() { vec![work] } else { areas };
                self.head_offset = head_offset;
                self.pos = self.clamped(self.pos);
                self.reset_motion();
                self.move_nest_with_the_window();
                let area = self.area();
                let size = self.size;
                if let Some(ob) = &mut self.onboard {
                    ob.on_layout(area, size);
                }
                let mut effects =
                    self.handle_layout_terrain(was_on_window_top, was_in_flight, had_support);
                if !effects
                    .iter()
                    .any(|e| matches!(e, Effect::MoveWindow { .. }))
                {
                    effects.insert(0, Effect::MoveWindow { pos: self.pos });
                }
                effects
            }
            Event::MenuRequest => vec![Effect::ShowMenu],
            Event::Mouse { pos, kind, now } => {
                match kind {
                    MouseKind::Move => {
                        self.perception.cursor_moved(pos, now);
                        self.perception.input_pulse(0.012);
                    }
                    MouseKind::Click => self.perception.input_pulse(0.3),
                    MouseKind::Wheel => self.perception.input_pulse(0.05),
                }
                vec![]
            }
            Event::Key => {
                self.perception.input_pulse(0.08);
                vec![]
            }
            Event::Focus {
                exe,
                title,
                category,
                rect,
                now,
                ..
            } => {
                self.perception.focus_changed(
                    &AppInfo {
                        name: exe,
                        category,
                    },
                    &title,
                    now,
                    &mut self.signals,
                );
                self.perception.set_focus_rect(rect);
                vec![]
            }
            Event::Observe {
                now,
                mono,
                idle_ms,
                offset_secs,
            } => {
                self.last_now = Some(now);
                self.bump_mono(mono);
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
                self.stats
                    .advance_adenosine(body, dt, self.behavior.adenosine_rates());
                self.age_months = crate::stats::advance_age(self.age_months, dt);
                let mut effects = self.usage_effects();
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
                            self.stats.apply(action);
                            self.behavior.note_action(action, mono);
                            self.apply_care_reaction(action, mono);
                        }
                        // 手动提醒的文字是主人写的，先照说。别的话内核不带，运行时拿着意图去问 mod 的 speech 钩子，
                        // 配了大模型时再由大模型接话。
                        if !say.text.is_empty() {
                            let kind = if matches!(say.reason, Reason::Reminder { .. }) {
                                crate::behavior::SpeechKind::AckRequired
                            } else {
                                crate::behavior::SpeechKind::Passive
                            };
                            self.say_with_kind(say.text.clone(), kind, mono, say.ms);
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
            Event::LocalHour { hour } => {
                self.behavior.set_local_hour(hour);
                vec![]
            }
            Event::Lifecycle { what, now } => {
                self.perception.lifecycle(what, now, &mut self.signals);
                if let Some(ob) = &mut self.onboard {
                    match what {
                        Lifecycle::Lock | Lifecycle::RemoteDisconnect | Lifecycle::Suspend => {
                            ob.set_paused(true, self.last_tick);
                        }
                        Lifecycle::Unlock | Lifecycle::RemoteConnect | Lifecycle::Resume => {
                            ob.set_paused(false, self.last_tick);
                        }
                        Lifecycle::Boot => {}
                    }
                }
                self.usage_effects()
            }
            Event::Windows(list) => self.handle_windows(list),
            Event::WindowTracked { id, state, now } => self.handle_window_tracked(id, state, now),
            Event::Action(action) => {
                let mut effects = Vec::new();
                if self.onboard.is_none()
                    && self.depart.is_none()
                    && !self.cover.is_active()
                    && !self.perception.password_focus
                {
                    self.stats.apply(action);
                    if self.stats.needs().fatigue < 75.0 {
                        let reaction_now = self.last_mono.unwrap_or(self.last_tick);
                        self.apply_care_reaction(action, reaction_now);
                    }
                    if let Some(now) = self.last_mono {
                        self.behavior.note_action(action, now);
                        if action == Action::Pet
                            && let Some(snd) = self.try_emit_sound(SoundCue::Purr, 0.70, now)
                        {
                            effects.push(snd);
                        }
                    }
                }
                effects
            }
            Event::InputAvailable(available) => {
                self.perception.input_available = available;
                vec![]
            }
            Event::PasswordFocus { focused, now } => {
                self.bump_mono(now);
                self.perception.password_focus = focused;
                let suppressed = self.behavior.suppresses_password_cover();
                let mut effects = Vec::new();
                if self.cover.set_password_focus(focused, suppressed, now) {
                    self.behavior.stop_for_privacy(now);
                    self.stage_prop.interrupt();
                    self.flush_peek_restore(&mut effects);
                    self.sync_external_gaze();
                    self.current_rig = None;
                } else if focused && suppressed && self.behavior.is_physical() {
                    self.behavior.clear_micros();
                }
                effects
            }
            Event::Menu { item, now } => {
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
                    if self.cover.is_active() || self.perception.password_focus {
                        self.stats.apply(action);
                        self.behavior.note_action(action, now);
                        self.sync_password_cover(now);
                        return vec![];
                    }
                    // 被摸被喂的时候猫可能在睡，先叫醒再说；用事件带来的时刻避免气泡立刻过期。
                    self.wake_behavior(now);
                    self.behavior.note_action(action, now);
                    let mut effects = vec![self.react(action)];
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
            Event::Perform {
                behavior,
                now: mono,
            } => {
                self.bump_mono(mono);
                if self.depart.is_some()
                    || self.cover.is_active()
                    || self.perception.password_focus
                    || self.onboard.is_some()
                {
                    return vec![];
                }
                // 只放行短动作，不许从外面把猫塞进睡觉或追逐。
                let prev = self.behavior.current;
                self.perform_behavior(behavior, mono);
                self.current_rig = None;
                let mut effects = Vec::new();
                if self.behavior.current != prev {
                    let cue = match self.behavior.current {
                        Behavior::Yawn => Some((SoundCue::Yawn, 0.65)),
                        Behavior::Greet => Some((SoundCue::Chirp, 0.70)),
                        Behavior::Watch => Some((SoundCue::Chirp, 0.55)),
                        Behavior::Nuzzle => Some((SoundCue::Purr, 0.65)),
                        Behavior::Knead => Some((SoundCue::Purr, 0.55)),
                        _ => None,
                    };
                    if let Some((c, g)) = cue
                        && let Some(snd) = self.try_emit_sound(c, g, mono)
                    {
                        effects.push(snd);
                    }
                }
                effects
            }
            Event::Peers(list) => {
                self.peers = list;
                vec![]
            }
            Event::PeerAction { id, action, now } => {
                self.bump_mono(now);
                if self.depart.is_none()
                    && self.onboard.is_none()
                    && !self.cover.is_active()
                    && !self.perception.password_focus
                {
                    self.behavior.note_peer_action(&id, action, now);
                }
                vec![]
            }
            Event::Reminders(list) => {
                self.mind.set_reminders(list);
                vec![]
            }
            Event::CatchUp { elapsed_ms } => {
                // 不在的这段时间猫在睡觉，最多补八小时。
                let slept_ms = elapsed_ms.min(8 * 3_600_000);
                self.behavior.catch_up_adenosine(&mut self.stats, slept_ms);
                self.age_months = crate::stats::advance_age(self.age_months, elapsed_ms);
                self.affect.tick(slept_ms);
                self.mind.back_from_sleep(slept_ms);
                vec![]
            }
            Event::OnboardStart {
                act,
                replay,
                name,
                now,
            } => {
                self.bump_mono(now);
                let was_held = self.behavior.is_held();
                self.behavior.cancel_occlusion_in_place(now);
                self.behavior.cancel_physical(now);
                self.clear_support();
                self.terrain_recheck = false;
                self.behavior.clear_recent_surfaces();
                let area = self.area();
                let size = self.size;
                let note = format!(
                    "{}\n{}",
                    self.breed.short_label(),
                    crate::stats::format_age(self.age_months)
                );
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
            Event::OnboardInput { input } => {
                let cursor = self.cursor.or(self.perception.cursor);
                let area = self.area();
                let size = self.size;
                let step = self
                    .onboard
                    .as_mut()
                    .map(|ob| ob.handle_input(input, cursor, area, size))
                    .unwrap_or_default();
                let now = self.last_mono.unwrap_or(self.last_tick);
                self.apply_onboard_step(step, now)
            }
            Event::Quit { reason } => self.quit(&reason),
            Event::RequestQuit { reason, now } => {
                self.bump_mono(now);
                self.request_quit(&reason, now)
            }
            Event::BubbleAck => {
                if self.behavior.bubble.take().is_some() {
                    vec![Effect::Present]
                } else {
                    vec![]
                }
            }
            Event::Pomodoro(cmd) => self.handle_pomodoro_command(cmd),
        }
    }
}
