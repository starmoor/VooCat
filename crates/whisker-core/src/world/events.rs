//! `World::handle` 除节拍与光标外其余输入事件的分发处理。
//! 子模块导航：观察节拍、菜单与开箱启动处理 `handlers`、轻戳与连续狂点处理 `poke`。

mod handlers;
mod poke;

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
            } => self.handle_observe(now, mono, idle_ms, offset_secs),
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
            } => self.handle_onboard_start(act, replay, name, now),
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
            Event::Poke { annoyed, now } => self.handle_poke(annoyed, now),
            Event::Pomodoro(cmd) => self.handle_pomodoro_command(cmd),
        }
    }
}
