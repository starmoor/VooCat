//! `World::handle` 除节拍与光标外其余输入事件的分发处理。
//! 子模块导航：拖拽与布局变更处理 `drag_and_layout`、观察节拍、菜单与开箱启动处理 `handlers`、轻戳与连续狂点处理 `poke`。

mod drag_and_layout;
mod handlers;
mod poke;

use super::*;

impl World {
    pub(super) fn handle_other(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { .. } | Event::Cursor { .. } => unreachable!("handled in World::handle"),
            Event::DragStart { .. } => self.handle_drag_start(),
            Event::DragDelta { dx, dy } => self.handle_drag_delta(dx, dy),
            Event::DragEnd => self.handle_drag_end(),
            Event::Layout {
                size,
                work,
                areas,
                head_offset,
                scale,
            } => self.handle_layout(size, work, areas, head_offset, scale),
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
                self.note_env_key_press();
                self.note_emergence_key();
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
            } => self.handle_observe(now, mono, idle_ms, offset_secs),
            Event::LocalHour { hour } => {
                self.apply_local_hour_with_circadian(hour);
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
            Event::Windows(list) => {
                let effects = self.handle_windows(list);
                if self.laser_blocked() {
                    self.exit_laser_safely(true);
                }
                if self.peek_box_blocked() {
                    self.exit_peek_box_safely();
                }
                if self.treat_blocked() {
                    self.exit_treat_safely();
                }
                if self.yarn_blocked() {
                    self.exit_yarn_safely();
                }
                if self.env_act_blocked() {
                    self.exit_env_act_safely();
                }
                if self.pawprints_blocked() {
                    self.exit_pawprints_safely();
                }
                if self.nest_nap_blocked() {
                    self.leave_nest_gracefully();
                }
                if self.peer_skit_blocked() {
                    self.exit_peer_skit_safely();
                }
                if self.water_bowl_blocked() {
                    self.exit_water_bowl_safely();
                }
                if self.breathing_blocked() {
                    self.exit_breathing_safely();
                }
                effects
            }
            Event::WindowTracked { id, state, now } => self.handle_window_tracked(id, state, now),
            Event::Action(action) => {
                let mut effects = Vec::new();
                if self.onboard.is_none()
                    && self.depart.is_none()
                    && !self.cover.is_active()
                    && !self.perception.password_focus
                {
                    let owner_now = self.last_mono.unwrap_or(self.last_tick);
                    self.note_owner_interaction(
                        owner_now,
                        matches!(action, Action::Eat | Action::Snack),
                    );
                    let pre_affect = self.affect;
                    let (accepted, bio_fx) = self.apply_bio_action(action, owner_now);
                    effects.extend(bio_fx);
                    effects.extend(self.sample_circadian_on_interaction());
                    if accepted {
                        if self.stats.needs().fatigue < 75.0 {
                            let post_affect = self.affect;
                            self.affect = pre_affect;
                            let reaction_now = self.last_mono.unwrap_or(self.last_tick);
                            self.apply_care_reaction(action, reaction_now);
                            self.affect = post_affect;
                        }
                        if let Some(now) = self.last_mono {
                            self.behavior.note_action(action, now);
                            if action == Action::Pet
                                && let Some(snd) = self.try_emit_sound(SoundCue::Purr, 0.70, now)
                            {
                                effects.push(snd);
                            }
                            if matches!(action, Action::Pet | Action::Play | Action::Snack) {
                                self.maybe_auto_pawprints(now, true);
                            }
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
                if focused {
                    self.cancel_active_companion_modes();
                }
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
            Event::Menu { item, now } => self.handle_menu(item, now),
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
                    && !self.do_not_disturb
                    && !self.pomodoro.is_quiet_focus()
                {
                    self.behavior.note_peer_action(&id, action, now);
                }
                vec![]
            }
            Event::Reminders(list) => {
                self.mind.set_reminders(list);
                vec![]
            }
            Event::CatchUp { elapsed_ms } => self.handle_catch_up(elapsed_ms),
            Event::OnboardStart {
                act,
                replay,
                name,
                now,
            } => {
                self.cancel_active_companion_modes();
                self.handle_onboard_start(act, replay, name, now)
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
            Event::Quit { reason } => {
                self.cancel_active_companion_modes();
                self.quit(&reason)
            }
            Event::RequestQuit { reason, now } => {
                self.bump_mono(now);
                self.cancel_active_companion_modes();
                self.request_quit(&reason, now)
            }
            Event::BubbleAck => {
                if self.behavior.bubble.take().is_some() {
                    vec![Effect::Present]
                } else {
                    vec![]
                }
            }
            Event::Poke { annoyed, now } => {
                self.note_owner_interaction(now, false);
                self.handle_poke(annoyed, now)
            }
            Event::Pomodoro(cmd) => self.handle_pomodoro_command(cmd),
            Event::LaserMode(enabled) => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                if enabled {
                    self.note_owner_interaction(now, false);
                }
                let mut fx = self.set_laser_mode(enabled);
                if enabled && self.laser_active() {
                    fx.extend(self.record_play_trust_and_habit(
                        Some(crate::stats::bonding::PlayTrustKind::Laser),
                        None,
                        now,
                    ));
                }
                fx
            }
            Event::PeekBox(cmd) => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                self.note_owner_interaction(now, false);
                let is_start = matches!(cmd, crate::event::PeekBoxCommand::Start);
                let mut fx = self.handle_peek_box_command(cmd);
                if is_start && self.peek_box_active() {
                    fx.extend(self.record_play_trust_and_habit(
                        Some(crate::stats::bonding::PlayTrustKind::PeekBox),
                        Some(crate::stats::habits::PlayHabitKind::PeekBox),
                        now,
                    ));
                }
                fx
            }
            Event::FeedTreat(kind) => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                self.note_owner_interaction(now, true);
                let mut fx = self.handle_feed_treat(kind);
                fx.extend(self.sample_circadian_on_interaction());
                fx
            }
            Event::YarnBall(cmd) => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                self.note_owner_interaction(now, false);
                let engaged = matches!(
                    cmd,
                    crate::event::YarnCommand::Spawn | crate::event::YarnCommand::Flick { .. }
                );
                let mut fx = self.handle_yarn_command(cmd);
                if engaged && self.yarn_active() {
                    fx.extend(self.record_play_trust_and_habit(
                        Some(crate::stats::bonding::PlayTrustKind::YarnBall),
                        Some(crate::stats::habits::PlayHabitKind::YarnBall),
                        now,
                    ));
                }
                fx
            }
            Event::Weather(kind) => self.handle_weather_command(kind),
            Event::Sunbath => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                let mut fx = self.handle_sunbath_start();
                if self.sunbath_active() {
                    fx.extend(self.record_play_trust_and_habit(
                        None,
                        Some(crate::stats::habits::PlayHabitKind::Sunbath),
                        now,
                    ));
                }
                fx
            }
            Event::ScratchBreak => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                let mut fx = self.handle_scratch_break_start();
                if self.scratch_break_active() {
                    fx.extend(self.record_play_trust_and_habit(
                        None,
                        Some(crate::stats::habits::PlayHabitKind::ScratchBreak),
                        now,
                    ));
                }
                fx
            }
            Event::StopEnvAct => self.handle_env_act_stop(),
            Event::Pawprints => self.handle_pawprints_trigger(),
            Event::PlaceNest(x) => self.handle_place_nest(x),
            Event::RemoveNest => self.handle_remove_nest(),
            Event::NapInNest => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                let mut fx = self.handle_nap_in_nest();
                if !fx.is_empty() {
                    fx.extend(self.record_play_trust_and_habit(
                        None,
                        Some(crate::stats::habits::PlayHabitKind::CozyNest),
                        now,
                    ));
                }
                fx
            }
            Event::PeerSkit(kind) => self.handle_peer_skit(kind),
            Event::StartQuickTimer { minutes, label } => {
                self.handle_start_quick_timer(minutes, label)
            }
            Event::CancelQuickTimer => self.handle_cancel_quick_timer(),
            Event::DrinkTogether => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                self.note_owner_interaction(now, false);
                self.handle_drink_together()
            }
            Event::TodoAllCleared => self.handle_todo_all_cleared(),
            Event::ToggleBreathingGuide { enable } => self.handle_toggle_breathing_guide(enable),
            Event::TogglePlant { enable } => self.handle_toggle_plant(enable),
            Event::WaterPlant => self.handle_water_plant(),
            Event::PreviewMilestoneEgg { tier } => self.handle_preview_milestone_egg(tier),
            Event::StartWindDown { kind, duration_ms } => {
                let now = self.last_mono.unwrap_or(self.last_tick);
                self.start_wind_down(kind, duration_ms, now)
            }
            Event::CancelWindDown => self.cancel_wind_down(),
        }
    }

    /// 遇到隐私聚焦、开箱、离场或退出时统一清理所有活跃陪伴模式（含定时收尾仪式）。
    fn cancel_active_companion_modes(&mut self) {
        self.exit_laser_safely(true);
        self.exit_peek_box_safely();
        self.exit_treat_safely();
        self.exit_yarn_safely();
        self.exit_env_act_safely();
        self.exit_pawprints_safely();
        self.leave_nest_gracefully();
        self.exit_peer_skit_safely();
        self.exit_water_bowl_safely();
        self.exit_breathing_safely();
        let _ = self.cancel_wind_down();
    }
}
