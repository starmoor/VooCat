//! 内核效果执行：窗口移动、渲染呈帧、语音插曲润色、开箱落盘与提示音播放。

use super::*;

const MOD_REWRITE_MIN_MS: u64 = 5000;

impl App {
    /// 执行一个效果。失败会向上传，由主循环决定是忍还是退。
    pub(in crate::runtime) fn execute(&mut self, effect: Effect) -> io::Result<()> {
        match effect {
            Effect::Log {
                level,
                target,
                message,
            } => {
                self.logger.log(level, &target, &message);
                if target == whisker_platform::bio_debug::BIO_LOG_TARGET {
                    self.bio_debug.ingest_raw_log(level, &message);
                    self.push_debug_log(&target, &message);
                }
            }
            Effect::Quit { code } => {
                self.platform.close_chat_input();
                self.hide_standalone_bubble();
                self.exit_code = Some(code);
            }
            Effect::MoveWindow { pos } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.move_to(pos)?;
                }
                self.follow_monitor(false)?;
                if let Err(e) = self.reposition_standalone_bubble() {
                    self.logger
                        .warn("bubble", &format!("移动独立发言气泡失败，已降级隐藏：{e}"));
                    self.hide_standalone_bubble();
                }
            }
            Effect::SetClickThrough { on } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.set_click_through(on)?;
                }
            }
            Effect::CaptureMouse { on } => {
                if !on {
                    self.drag_anchor = None;
                    self.drag_active = false;
                }
                if let Some(surface) = self.surface.as_mut() {
                    surface.capture_mouse(on);
                }
            }
            Effect::Present => {
                let now = self.clock.mono();
                // 说了什么、换了什么行为都记一笔，事后从日志就能复盘猫做过什么。
                let speech = self.world.speech(now).map(str::to_string);
                if speech != self.last_speech {
                    if let Some(text) = &speech {
                        self.logger.info("say", text);
                    }
                    self.last_speech = speech;
                }
                let behavior = self.world.behavior();
                if Some(behavior) != self.last_behavior {
                    self.logger.info("behavior", behavior.label());
                    self.push_debug_log("behavior", behavior.label());
                    self.last_behavior = Some(behavior);
                }
                let rig = self.world.rig_pose(self.world.last_tick().unwrap_or(now));
                let use_standalone = self.uses_standalone_bubble();
                let rendered = render_rig_scene_with_options(self, &rig, use_standalone)?;
                self.frame = rendered.frame;
                self.bubble_actions = rendered.bubble_actions;
                self.frames += 1;
                self.fps_window_frames += 1;
                let elapsed = now.0.saturating_sub(self.fps_window_start.0);
                if elapsed >= 500 {
                    self.current_fps = (self.fps_window_frames as f32) * 1000.0 / (elapsed as f32);
                    self.fps_window_start = now;
                    self.fps_window_frames = 0;
                }
                if let Some(surface) = self.surface.as_mut() {
                    surface.present(&self.frame)?;
                }
                if use_standalone && let Err(e) = self.sync_standalone_bubble(&rig, now) {
                    self.logger
                        .warn("bubble", &format!("同步独立发言气泡失败，已降级隐藏：{e}"));
                    self.hide_standalone_bubble();
                }
            }
            Effect::RecordUsage(span) => {
                if let Some(log) = self.usage_log.as_mut() {
                    // 单条写失败只记日志，不影响主循环。
                    if let Err(e) = log.append(&span, self.platform.local_offset_secs(span.start)) {
                        self.logger.warn("usage", &format!("焦点时段没写进盘：{e}"));
                    }
                }
            }
            Effect::Speak { reason, text, ms } => {
                if reason.speak_tier() == SpeakTier::Flavor {
                    let now = self.clock.mono();
                    if self.can_show_flavor(now)
                        && let Some(line) = self.mod_speech(&reason, &text)
                    {
                        let now = self.clock.mono();
                        if self.can_show_flavor(now) {
                            self.world.say(line, now, ms);
                        }
                    }
                    return Ok(());
                }
                if let whisker_core::mind::Reason::Reminder { id } = &reason {
                    if self.world.is_departing() || self.exit_code.is_some() {
                        self.restore_or_clear_misshown_reminder(id, self.clock.mono());
                        return Ok(());
                    }
                    if !self.queue_or_show_reminder(id.clone(), text.clone(), ms) {
                        return Ok(());
                    }
                } else if self.world.cover_phase() != CoverPhase::Off
                    || self.world.perception().password_focus
                    || self.world.is_onboarding()
                    || self.world.is_departing()
                {
                    return Ok(());
                }
                // 规则版的话已生效：先问 mod 改写（至少挂 5 秒），再交给大模型润色。
                let text = match self.mod_speech(&reason, &text) {
                    Some(rewritten) => {
                        let now = self.clock.mono();
                        if let whisker_core::mind::Reason::Reminder { id } = &reason {
                            if let Some(active) = self.active_reminder.as_mut()
                                && active.id == *id
                            {
                                active.text = rewritten.clone();
                            }
                            self.world.say_reminder(id.clone(), rewritten.clone(), now);
                        } else if self.active_reminder.is_none()
                            && !self.has_ack_required_bubble(now)
                        {
                            self.world.say_with_kind(
                                rewritten.clone(),
                                whisker_core::behavior::SpeechKind::Passive,
                                now,
                                ms.max(MOD_REWRITE_MIN_MS),
                            );
                        }
                        rewritten
                    }
                    None => text,
                };
                let local = self.local_now();
                if let Some(brain) = self.brain.as_mut()
                    && !brain.ask(
                        &self.world,
                        local,
                        brain::Ask::React {
                            reason,
                            fallback: text,
                            ms,
                        },
                    )
                {
                    if brain.is_dead() {
                        self.logger.warn("llm", "大模型工作线程没了，这件事不问了");
                    } else {
                        self.logger
                            .info("llm", "上一件同类的事还没想完，这件不问了");
                    }
                }
            }
            Effect::ShowMenu => self.open_context_menu()?,
            Effect::ShowDebug => self.toggle_debug(),
            Effect::ShowSettings => {
                if let Some(ev) = self.open_settings() {
                    self.feed(vec![ev])?;
                }
            }
            Effect::ReplayOnboard => {
                let now = self.clock.mono();
                let name = self.persona.name.clone();
                self.platform.close_chat_input();
                self.pending_onboard_call = None;
                self.feed(vec![Event::OnboardStart {
                    act: whisker_core::onboard::OnboardAct::Package,
                    replay: true,
                    name,
                    now,
                }])?;
            }
            Effect::OnboardProgress(flags) => {
                let progress = crate::onboard::Progress {
                    calmed: flags.calmed,
                    named: flags.named,
                    called: flags.called,
                    done: flags.done,
                };
                if let Err(e) = progress.save(&self.dirs) {
                    self.logger
                        .warn("onboard", &format!("保存开箱进度失败：{e}"));
                }
            }
            Effect::OnboardSaveName { name } => {
                if let Err(e) = crate::onboard::save_name(&self.dirs, &name) {
                    self.logger.warn("onboard", &format!("保存猫名失败：{e}"));
                } else {
                    self.persona.name = name;
                }
            }
            Effect::OnboardSaveLlm => {
                if let Some((_, call)) = self.pending_onboard_call.take() {
                    if let Err(e) = crate::onboard::save_llm(&self.dirs, &call) {
                        self.logger
                            .warn("onboard", &format!("保存大模型配置失败：{e}"));
                    } else {
                        self.reload_llm();
                    }
                }
            }
            Effect::PlaySound { cue, gain } => {
                self.platform
                    .play_sound(cue, gain, self.settings.volume, self.settings.muted);
            }
        }
        Ok(())
    }
}
