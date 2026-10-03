//! `World::handle` 除节拍与光标外其余输入事件的分发处理。

use super::*;

impl World {
    pub(super) fn handle_other(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { .. } | Event::Cursor { .. } => unreachable!("handled in World::handle"),
            Event::DragStart { .. } => {
                if self.onboard.is_some() {
                    let area = self.area();
                    let size = self.size;
                    let step = self
                        .onboard
                        .as_mut()
                        .map(|ob| ob.on_cat_click(area, size))
                        .unwrap_or_default();
                    return self.apply_onboard_step(step);
                }
                self.dragging = true;
                self.fall_target_y = None;
                self.fall_vy = 0.0;
                self.landing_fx_ms = None;
                // 状态与发出去的效果一起改，之后的光标事件与节拍才不会重复发同一条效果。
                self.click_through = false;
                vec![
                    Effect::CaptureMouse { on: true },
                    Effect::SetClickThrough { on: false },
                ]
            }
            Event::DragDelta { dx, dy } => {
                if !self.dragging {
                    return vec![];
                }
                // 先饱和再加，越界的增量交给 clamped 夹，不在加法上溢出。
                self.pos = self.clamped(Point::new(
                    self.pos.x.saturating_add(dx),
                    self.pos.y.saturating_add(dy),
                ));
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::DragEnd => {
                // 没在拖动就什么都不发，与 DragDelta 一致。运行时逢左键松开必发 DragEnd，
                // 不保证之前有 DragStart。
                if !self.dragging {
                    return vec![];
                }
                // 不同步穿透：此刻手里的光标信息可能是拖动途中的旧值，
                // 下一次轮询带着新位置来时会重新同步，最多晚一个轮询间隔。
                self.dragging = false;
                let scale = self.scale.max(0.5);
                let floor = crate::behavior::floor_y(&self.area(), &self.rect());
                let drop = (DROP_OFFSET_Y * scale).round() as i32;
                let target_y = self.pos.y.saturating_add(drop).min(floor);
                if target_y > self.pos.y + 2 {
                    // 松手后只在落点下方轻微坠落一小段，触地瞬间压扁缓冲并显现临时地面，不掉到屏幕最底。
                    self.fall_target_y = Some(target_y);
                    self.fall_vy = (self.win_vel[1] * scale).clamp(0.0, 650.0 * scale);
                } else {
                    self.fall_target_y = None;
                    self.fall_vy = 0.0;
                    self.landing_fx_ms = Some(0);
                    self.landing_impact = 0.45;
                    self.rig_blender.apply_impulse(0.0, 180.0, 0.0);
                }
                vec![Effect::CaptureMouse { on: false }]
            }
            Event::Layout {
                size,
                work,
                areas,
                head_offset,
                scale,
            } => {
                self.scale = if scale.is_finite() && scale > 0.0 {
                    scale
                } else {
                    1.0
                };
                self.size = Point::new(size.x.max(1), size.y.max(1));
                self.work = work;
                self.areas = if areas.is_empty() { vec![work] } else { areas };
                self.head_offset = head_offset;
                self.pos = self.clamped(self.pos);
                self.prev_pos = self.pos;
                self.win_vel = [0.0, 0.0];
                self.fall_target_y = None;
                self.fall_vy = 0.0;
                self.move_nest_with_the_window();
                let area = self.area();
                let size = self.size;
                if let Some(ob) = &mut self.onboard {
                    ob.on_layout(area, size);
                }
                vec![Effect::MoveWindow { pos: self.pos }]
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
                let dt = self
                    .last_observe
                    .map(|last| mono.0.saturating_sub(last.0))
                    .unwrap_or(0)
                    .min(5000);
                self.last_observe = Some(mono);
                self.cover.tick(mono);
                self.sync_password_cover(mono);
                self.perception.tick(mono, now, idle_ms, &mut self.signals);
                if self.onboard.is_some() {
                    self.seen = self.signals.len();
                    return self.usage_effects();
                }
                // 睡觉时按睡觉的速率演化数值。
                let body = if self.behavior.current == Behavior::Sleep {
                    BodyState::Sleeping
                } else {
                    BodyState::Awake
                };
                self.stats.advance(body, dt);
                let mut effects = self.usage_effects();
                let rect = self.rect();
                self.move_nest_with_the_window();
                // 这里逐字段借用：上下文借着感知与工作区的同时，还要改行为层与心思。
                let ctx = BehaviorContext {
                    perception: &self.perception,
                    needs: self.stats.needs(),
                    window: rect,
                    work: self.area(),
                    scale: self.scale,
                    peers: &self.peers,
                };
                let prev_behavior = self.behavior.current;
                // 被拖着或输密码捂眼时行为层不推进：不挪窗口、不掏键盘、不打扰。
                if !self.dragging
                    && !self.cover.is_active()
                    && let Some(pos) = self.behavior.tick(mono, dt, &ctx)
                {
                    let pos = clamp_point(pos, &self.area(), &rect);
                    if pos != self.pos {
                        self.pos = pos;
                        effects.push(Effect::MoveWindow { pos });
                    }
                }
                if self.behavior.current == Behavior::Nuzzle && prev_behavior != Behavior::Nuzzle {
                    self.stats.apply(Action::Pet);
                }
                if self.behavior.has_heading() {
                    self.anim.face(self.behavior.facing_left);
                } else {
                    self.behavior.facing_left = self.anim.facing_left();
                }
                // 捂眼期间保持安静，不发提醒也不打断。
                if !self.cover.is_active() {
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
                        self.behavior.wake(mono, &ctx);
                        if let Some(action) = say.with {
                            self.stats.apply(action);
                            if action == Action::Stretch {
                                self.behavior.perform(
                                    crate::behavior::Behavior::Stretch,
                                    mono,
                                    &ctx,
                                );
                            }
                        }
                        // 手动提醒的文字是主人写的，先照说。别的话内核不带，运行时拿着意图去问 mod 的 speech 钩子，
                        // 配了大模型时再由大模型接话。
                        if !say.text.is_empty() {
                            self.say(say.text.clone(), mono, say.ms);
                        }
                        effects.push(Effect::Speak {
                            text: say.text,
                            ms: say.ms,
                            reason: say.reason,
                        });
                    }
                }
                self.sync_external_gaze();
                self.seen = self.signals.len();
                effects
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
                self.perception.snapshot_windows(list);
                vec![]
            }
            Event::Action(action) => {
                if self.onboard.is_none() {
                    self.stats.apply(action);
                }
                vec![]
            }
            Event::InputAvailable(available) => {
                self.perception.input_available = available;
                vec![]
            }
            Event::PasswordFocus { focused, now } => {
                self.perception.password_focus = focused;
                let sleeping = self.behavior.current == Behavior::Sleep;
                if self.cover.set_password_focus(focused, sleeping, now) {
                    self.behavior.stop_for_privacy(now);
                    self.sync_external_gaze();
                }
                vec![]
            }
            Event::Menu { item, now } => {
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
                    return self.quit("menu");
                }
                if self.onboard.is_some() {
                    return vec![];
                }
                // 被摸被喂的时候猫可能在睡，先叫醒再说。
                if let Some(action) = MENU_ACTIONS.get(item).copied() {
                    // 用事件带来的时刻。菜单可能开了好一会儿，拿上一拍的时刻当现在，
                    // 气泡的截止时刻会落在菜单打开之前，那句话一帧都显示不出来。
                    let mono = now;
                    let ctx = BehaviorContext {
                        perception: &self.perception,
                        needs: self.stats.needs(),
                        window: self.rect(),
                        work: self.area(),
                        scale: self.scale,
                        peers: &self.peers,
                    };
                    self.behavior.wake(mono, &ctx);
                    let effect = self.react(action);
                    return vec![effect];
                }
                vec![]
            }
            Event::Perform {
                behavior,
                now: mono,
            } => {
                if self.cover.is_active() || self.onboard.is_some() {
                    return vec![];
                }
                // 只放行短动作，不许从外面把猫塞进睡觉或追逐。
                let ctx = BehaviorContext {
                    perception: &self.perception,
                    needs: self.stats.needs(),
                    window: self.rect(),
                    work: self.area(),
                    scale: self.scale,
                    peers: &self.peers,
                };
                self.behavior.perform(behavior, mono, &ctx);
                vec![]
            }
            Event::Peers(list) => {
                self.peers = list;
                vec![]
            }
            Event::Reminders(list) => {
                self.mind.set_reminders(list);
                vec![]
            }
            Event::CatchUp { elapsed_ms } => {
                // 不在的这段时间猫在睡觉，最多补八小时。
                let slept_ms = elapsed_ms.min(8 * 3_600_000);
                self.stats.advance(BodyState::Sleeping, slept_ms);
                self.mind.back_from_sleep(slept_ms);
                vec![]
            }
            Event::OnboardStart {
                act,
                replay,
                name,
                now,
            } => {
                self.dragging = false;
                let area = self.area();
                let size = self.size;
                let (st, pos) = OnboardState::new(act, replay, name, area, size, now);
                self.pos = self.clamped(pos);
                self.prev_pos = self.pos;
                self.win_vel = [0.0, 0.0];
                self.fall_target_y = None;
                self.fall_vy = 0.0;
                self.onboard = Some(st);
                self.smoothed_pose = None;
                self.rig_blender.reset();
                self.current_rig = None;
                vec![Effect::MoveWindow { pos: self.pos }]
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
                self.apply_onboard_step(step)
            }
            Event::Quit { reason } => self.quit(&reason),
        }
    }
}
