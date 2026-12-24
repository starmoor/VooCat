//! 非阻塞弹窗（设置面板、我的猫咪档案、今日便签）的每帧结果轮询与关闭后应用逻辑。

use std::sync::{atomic::Ordering, mpsc};

use super::*;

impl App {
    /// 主循环每帧调用：回收已关闭的非阻塞弹窗结果与即时生效设置并立即落盘与热更新。
    pub(in crate::runtime) fn poll_modeless_dialogs(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(live) = whisker_platform::settings::take_live_patch() {
            self.apply_live_settings_patch(live);
        }
        if let Some(patch) = self.platform.poll_settings_modeless()
            && let Some(ev) = self.finish_settings_dialog(Ok(patch))
        {
            events.push(ev);
        }
        if let Some(patch) = poll_native_pet_profile() {
            self.finish_pet_profile(patch);
        }
        if let Some(updated) = poll_native_sticky_notes() {
            self.finish_sticky_notes(updated);
        }
        if self.update_quit.swap(false, Ordering::AcqRel) {
            events.push(Event::RequestQuit {
                reason: "自动更新重启".into(),
                now: self.clock.mono(),
            });
        }
        if let Some(rx) = self.startup_update_rx.as_ref() {
            match rx.try_recv() {
                Ok(whisker_platform::settings::UpdateCheckOutcome::Available(info)) => {
                    self.startup_update_rx = None;
                    self.logger
                        .info("updater", &format!("静默检查发现新版本 v{}", info.version));
                    if !self.quick_chat_blocked() {
                        let msg = format!(
                            "发现新版本 v{} 啦，去设置 → 软件更新可以一键升级~",
                            info.version
                        );
                        self.world.say(msg, self.clock.mono(), 7000);
                    }
                }
                Ok(_) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.startup_update_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        events
    }

    /// 消费设置面板推送的非关键项即时快照：合并落盘并立刻热更新外观、缩放、配饰、微天气与白噪音。
    pub(super) fn apply_live_settings_patch(
        &mut self,
        live: whisker_platform::settings::LiveSettingsPatch,
    ) {
        let prev_weather_mode = self.settings.weather_mode;
        let prev_weather_manual = self.settings.weather_manual;
        let prev_weather_city = self.settings.weather_city.clone();
        let prev_pet_scale_pct = self.settings.pet_scale_pct;
        let (next, warnings) = crate::settings::apply_live_patch(
            &self.dirs,
            self.platform.as_ref(),
            &self.settings,
            &live,
        );
        self.settings = next;
        self.apply_world_settings();
        if self.settings.pet_scale_pct != prev_pet_scale_pct
            && let Err(e) = self.follow_monitor(true)
        {
            self.logger
                .warn("settings", &format!("实时更新小猫大小失败：{e}"));
        }
        self.look.accessories = self.settings.accessory_set();
        self.on_weather_settings_changed(
            prev_weather_mode,
            prev_weather_manual,
            &prev_weather_city,
        );
        self.sync_ambient_audio();
        for w in warnings {
            self.logger.warn("settings", &w);
        }
    }

    pub(super) fn finish_settings_dialog(
        &mut self,
        patch_res: io::Result<Option<whisker_platform::settings::SettingsPatch>>,
    ) -> Option<Event> {
        let extras = whisker_platform::settings::take_session();
        if extras.mods_reload_requested {
            let _ = self.reload_mods();
        }
        let patch = patch_res
            .map_err(|e| {
                self.logger
                    .warn("settings", &format!("打开设置面板失败：{e}"))
            })
            .ok()?;
        let mut renamed_self = self.apply_instance_renames(&extras.renamed_instances);
        let (mut del_self, mut del_peers) = (false, Vec::new());
        for id in extras.delete_instance_ids {
            if whisker_core::paths::is_safe_id(&id) {
                if id == self.id {
                    del_self = true;
                } else {
                    del_peers.push(id);
                }
            }
        }
        let (mut quit_self, mut stop_peers) = (false, Vec::new());
        for id in patch.iter().flat_map(|p| p.stop_instance_ids.iter()) {
            if id == &self.id {
                quit_self = true;
            } else {
                stop_peers.push(id.clone());
            }
        }
        crate::settings::spawn_peer_ops(&self.platform, &self.dirs, stop_peers, del_peers);
        if del_self {
            self.logger =
                whisker_core::logging::Logger::stderr(whisker_core::logging::LogLevel::Error);
            self.profile_path = std::path::PathBuf::new();
            let _ = crate::settings::remove_instance_dir(&self.dirs, &self.id);
            return Some(Event::RequestQuit {
                reason: "设置面板删除当前实例".into(),
                now: self.clock.mono(),
            });
        }
        let Some(patch) = patch else {
            if renamed_self && self.brain.is_some() {
                self.reload_llm();
            }
            return None;
        };
        let outcome = crate::settings::apply_patch(
            &self.dirs,
            self.platform.as_ref(),
            &self.settings,
            &patch,
        );
        let prev_weather_mode = self.settings.weather_mode;
        let prev_weather_manual = self.settings.weather_manual;
        let prev_weather_city = self.settings.weather_city.clone();
        let prev_pet_scale_pct = self.settings.pet_scale_pct;
        self.settings = outcome.settings;
        if let Some(next_bedtime) = extras.new_bedtime_hhmm
            && next_bedtime != self.settings.bedtime_hhmm
        {
            self.mutate_setting(|s| s.bedtime_hhmm = next_bedtime);
        }
        self.apply_world_settings();
        if self.settings.pet_scale_pct != prev_pet_scale_pct
            && let Err(e) = self.follow_monitor(true)
        {
            self.logger
                .warn("settings", &format!("更新小猫大小失败：{e}"));
        }
        self.look.accessories = self.settings.accessory_set();
        self.on_weather_settings_changed(
            prev_weather_mode,
            prev_weather_manual,
            &prev_weather_city,
        );
        self.sync_ambient_audio();
        for w in outcome.warnings {
            self.logger.warn("settings", &w);
        }
        if let Some(msg) = outcome
            .data_dir_saved
            .then_some("数据目录已保存，重启后生效")
            .or_else(|| {
                patch
                    .data_dir
                    .is_some()
                    .then_some("数据目录保存失败，请查看日志")
            })
        {
            if outcome.data_dir_saved {
                self.logger.info("settings", msg);
            }
            if !self.quick_chat_blocked() {
                self.world.say(msg, self.clock.mono(), 5000);
            }
        }
        if let Some(raw) = extras.new_cat_name.as_deref() {
            renamed_self |= self.apply_instance_renames(&[(self.id.clone(), raw.to_string())]);
        }
        if outcome.llm_changed || (renamed_self && self.brain.is_some()) {
            self.reload_llm();
        }
        if outcome.reminders_changed {
            match self.reload_reminders() {
                Ok(()) => self.broadcast_reload_reminders(),
                Err(e) => self
                    .logger
                    .warn("settings", &format!("重读提醒表失败：{e}")),
            }
        }
        if patch.start_new_instance {
            self.start_new_instance();
        }
        quit_self.then(|| Event::Quit {
            reason: "设置面板停止实例".into(),
        })
    }

    pub(super) fn finish_pet_profile(
        &mut self,
        patch: Option<whisker_platform::pet_profile::PetProfilePatch>,
    ) {
        let Some(patch) = patch else {
            return;
        };
        let renamed = self.apply_instance_renames(&[(self.id.clone(), patch.name)]);
        let next_age = whisker_core::stats::sanitize_age(patch.age_months);
        let mut snap = self.world.snapshot();
        let stats_changed =
            snap.breed != patch.breed || (snap.age_months - next_age).abs() > f32::EPSILON;
        if stats_changed {
            let breed_changed = snap.breed != patch.breed;
            snap.breed = patch.breed;
            snap.age_months = next_age;
            self.world.restore(snap);
            if breed_changed {
                self.apply_mod_look();
            }
        }
        let next_cling = crate::settings::clamp_personality_trait(patch.personality_clinginess);
        let next_tsun = crate::settings::clamp_personality_trait(patch.personality_tsundere);
        let next_chat = crate::settings::clamp_personality_trait(patch.personality_chattiness);
        let personality_changed = next_cling != self.settings.personality_clinginess
            || next_tsun != self.settings.personality_tsundere
            || next_chat != self.settings.personality_chattiness;
        if personality_changed {
            self.mutate_setting(|s| {
                s.personality_clinginess = next_cling;
                s.personality_tsundere = next_tsun;
                s.personality_chattiness = next_chat;
            });
            self.sync_brain_chat_tone();
        }
        let memory_changed = self.apply_memory_patch(&patch.add_memories, &patch.remove_memories);
        if stats_changed || memory_changed {
            self.save_profile();
        }
        if renamed && self.brain.is_some() {
            self.reload_llm();
        }
        if renamed || stats_changed || memory_changed || personality_changed {
            let after = self.clock.mono();
            if !self.quick_chat_blocked() {
                let msg = if !renamed && !stats_changed && !memory_changed && personality_changed {
                    format!(
                        "对话性格已更新：粘人 {next_cling} / 傲娇 {next_tsun} / 话痨 {next_chat}"
                    )
                } else if !renamed && !stats_changed && memory_changed {
                    format!(
                        "记事本已更新，现在记住 {} 件事啦",
                        self.current_memory_notes().len()
                    )
                } else {
                    format!(
                        "档案已更新：{}（{} · {}）",
                        self.persona.name,
                        self.world.breed().short_label(),
                        whisker_core::stats::format_age(self.world.age_months())
                    )
                };
                self.world.say(msg, after, 3600);
            }
        }
    }

    pub(super) fn finish_sticky_notes(
        &mut self,
        updated: Option<whisker_platform::sticky_notes::StickyNoteList>,
    ) {
        let Some((path, before)) = self.pending_sticky_notes.take() else {
            return;
        };
        let Some(updated) = updated else {
            return;
        };
        if let Err(e) = save_sticky_notes(&path, &updated) {
            self.logger
                .warn("sticky_notes", &format!("保存今日便签失败：{e}"));
        }
        let newly_done = updated.newly_completed_since(&before);
        if newly_done > 0 {
            let after = self.clock.mono();
            if updated.all_completed() {
                self.world.note_mono(after);
                let _ = self.feed(vec![Event::TodoAllCleared]);
            }
            if !self.quick_chat_blocked() {
                let msg = if updated.all_completed() {
                    format!(
                        "哇！今天 {} 个小目标全都搞定啦，必须给你贴一朵小红花喵！",
                        updated.items.len()
                    )
                } else if newly_done == 1 {
                    format!(
                        "又划掉一个小目标啦（{}/{}），继续保持节奏喵！",
                        updated.done_count(),
                        updated.items.len()
                    )
                } else {
                    format!(
                        "一口气完成了 {} 个目标（{}/{}），太厉害啦！",
                        newly_done,
                        updated.done_count(),
                        updated.items.len()
                    )
                };
                self.world.say(msg, after, 4600);
            }
        }
    }
}

#[cfg(windows)]
fn poll_native_pet_profile() -> Option<Option<whisker_platform::pet_profile::PetProfilePatch>> {
    whisker_platform_win::pet_profile_dialog::poll_result()
}

#[cfg(not(windows))]
fn poll_native_pet_profile() -> Option<Option<whisker_platform::pet_profile::PetProfilePatch>> {
    None
}

#[cfg(windows)]
fn poll_native_sticky_notes() -> Option<Option<whisker_platform::sticky_notes::StickyNoteList>> {
    whisker_platform_win::sticky_notes_window::poll_result()
}

#[cfg(not(windows))]
fn poll_native_sticky_notes() -> Option<Option<whisker_platform::sticky_notes::StickyNoteList>> {
    None
}
