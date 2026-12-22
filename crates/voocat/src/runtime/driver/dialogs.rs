//! 调试面板切换、托盘右键菜单、原生设置面板与实例重命名收口。

use std::sync::{Arc, Mutex};

use super::*;

impl App {
    /// 切换调试面板并在打开后立即推送一帧快照。
    pub(super) fn toggle_debug(&mut self) {
        if let Err(e) = self.platform.toggle_debug_window() {
            self.logger.warn("debug", &format!("切换调试面板失败：{e}"));
        } else {
            self.maybe_update_debug_window(self.clock.mono(), true);
        }
    }

    /// 托盘右键菜单：调试面板、设置、新开一只猫、退出。
    pub(super) fn open_tray_menu(&mut self) -> Option<Event> {
        const TRAY_ITEMS: &[&str] = &["调试面板…", "设置…", "新开一只猫", "退出 VooCat"];
        let opened = std::time::Instant::now();
        let picked = self.surface.as_mut().and_then(|s| {
            s.popup_menu(TRAY_ITEMS)
                .map_err(|e| self.logger.warn("run", &format!("弹出托盘菜单失败：{e}")))
                .ok()
                .flatten()
        });
        self.modal_time += opened.elapsed();
        match picked {
            Some(0) => {
                self.toggle_debug();
                None
            }
            Some(1) => self.open_settings(),
            Some(2) => {
                self.start_new_instance();
                None
            }
            Some(3) => Some(Event::RequestQuit {
                reason: "托盘菜单退出".into(),
                now: self.clock.mono(),
            }),
            _ => None,
        }
    }

    fn start_new_instance(&mut self) {
        let next_id = crate::instances::next_instance_id(&self.dirs, Some(&self.id));
        match crate::instances::spawn_instance(&next_id) {
            Ok(()) => self.logger.info("run", &format!("已拉起新实例 {next_id}")),
            Err(e) => self
                .logger
                .warn("run", &format!("拉起新实例 {next_id} 失败：{e}")),
        }
    }

    /// 打开原生设置面板，保存后落盘并热重载。
    pub(super) fn open_settings(&mut self) -> Option<Event> {
        let view = crate::settings::build_view(
            &self.dirs,
            self.platform.as_ref(),
            &self.settings,
            &self.id,
        );
        whisker_platform::settings::begin_session(self.persona.name.clone());
        whisker_platform::settings::set_bedtime_hhmm(self.settings.bedtime_hhmm.clone());
        whisker_platform::settings::set_instance_names(crate::settings::collect_instance_names(
            &self.dirs,
            &view.instances,
            &self.id,
            &self.persona.name,
        ));
        let dirs_for_models = self.dirs.clone();
        whisker_platform::settings::set_model_fetcher(Some(Arc::new(move |req| {
            crate::llm_config::fetch_models_for_query(
                Some(&dirs_for_models),
                &req.provider,
                &req.base_url,
                &req.api_key,
            )
        })));
        let mods_dir = self.dirs.mods_dir();
        let snapshot = crate::settings::mods::ModHostSnapshot {
            bundled_ids: self
                .mods
                .bundled_ids()
                .into_iter()
                .map(str::to_string)
                .collect(),
            summary: self.mods.summary(),
        };
        let initial_mods =
            crate::settings::mods::list_mods(&mods_dir, &snapshot, crate::builtin::all(), false);
        whisker_platform::settings::set_initial_mods(initial_mods);
        let shared_snapshot = Arc::new(Mutex::new(snapshot));
        let session_token = whisker_platform::settings::current_session_token();
        whisker_platform::settings::set_mod_handler(Some(Arc::new(move |action| {
            let mut guard = shared_snapshot.lock().unwrap_or_else(|e| e.into_inner());
            let (outcome, dirty) = crate::settings::mods::handle_action(
                &mods_dir,
                &mut guard,
                crate::builtin::all(),
                action,
            )?;
            if dirty {
                let _ = whisker_platform::settings::mark_mods_reload_requested_for(session_token);
            }
            Ok(outcome)
        })));
        let dirs_for_tokens = self.dirs.clone();
        let clock_for_tokens = self.clock.clone();
        let platform_for_tokens = Arc::clone(&self.platform);
        whisker_platform::settings::set_token_usage_loader(Some(Arc::new(move || {
            let unix = clock_for_tokens.unix();
            let offset = platform_for_tokens.local_offset_secs(unix);
            let (day, _) = whisker_core::time::local_parts(unix, offset);
            crate::settings::token_usage::load_view(&dirs_for_tokens, day)
        })));
        let opened = std::time::Instant::now();
        let patch_res = self.platform.open_settings_dialog(&view);
        self.modal_time += opened.elapsed();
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
        self.settings = outcome.settings;
        if let Some(next_bedtime) = extras.new_bedtime_hhmm
            && next_bedtime != self.settings.bedtime_hhmm
        {
            self.mutate_setting(|s| s.bedtime_hhmm = next_bedtime);
        }
        self.apply_world_settings();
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

    fn apply_instance_renames(&mut self, renames: &[(String, String)]) -> bool {
        let mut renamed_self = false;
        for (id, raw) in renames {
            if let Ok(name) = crate::onboard::check_name(raw, self.font.as_ref()) {
                let is_self = id == &self.id;
                if let Err(e) =
                    crate::settings::save_instance_cat_name(&self.dirs, id, &name, is_self)
                {
                    self.logger
                        .warn("settings", &format!("保存实例猫名失败：{e}"));
                } else if is_self && name != self.persona.name {
                    self.persona.name = name;
                    self.sync_mod_context();
                    renamed_self = true;
                }
            }
        }
        renamed_self
    }

    /// 打开「我的猫咪」档案与成长卡片弹窗，保存后同步更新猫名、品种、猫龄、性格倾向与显式长期记忆并落盘。
    pub(in crate::runtime) fn open_pet_profile(&mut self) {
        let now = self.clock.mono();
        let companion_days = self.estimate_companion_days(now);
        let needs = self.world.needs();
        let (stage, note) =
            whisker_platform::pet_profile::intimacy_milestone(companion_days, needs.happiness);
        let today_summary = self.today_review_headline(now);
        let focus_week_bar = self.recent_focus_week_bar(now);
        let mood_week_bar = {
            let offset = self.local_offset(now);
            let (today, _) = whisker_core::time::local_parts(self.clock.unix(), offset);
            crate::usage_summary::mood::load(&self.dirs)
                .recent_7_day_mood_bar(today)
                .unwrap_or_default()
        };
        let memories = self.current_memory_notes();
        let has_today_focus =
            !today_summary.contains("打了个盹") && !today_summary.contains("还没翻到使用记录");
        let milestones = self.world.milestone_snapshot();
        let pedometer = self.world.pedometer_snapshot();
        let pedometer_summary = whisker_platform::pet_profile::format_pedometer_summary(
            pedometer.steps_today,
            pedometer.window_jumps_today,
        );
        let badges = whisker_platform::pet_profile::derive_achievement_badges(
            companion_days,
            needs.happiness,
            memories.len(),
            has_today_focus,
            milestones,
        );
        let view = whisker_platform::pet_profile::PetProfileView {
            name: self.persona.name.clone(),
            breed: self.world.breed(),
            age_months: self.world.age_months(),
            body_shape: whisker_platform::pet_profile::body_shape_label(needs.weight).to_string(),
            personality_label: self.world.personality_label().to_string(),
            mood_summary: whisker_platform::pet_profile::mood_summary(
                self.world.mood(),
                self.world.affect(),
            ),
            affect: self.world.affect(),
            companion_days,
            intimacy_stage: stage.to_string(),
            intimacy_note: note.to_string(),
            today_summary,
            pedometer_summary,
            focus_week_bar,
            mood_week_bar,
            badges,
            personality_clinginess: self.settings.personality_clinginess,
            personality_tsundere: self.settings.personality_tsundere,
            personality_chattiness: self.settings.personality_chattiness,
            memories,
        };
        let opened = std::time::Instant::now();
        let res = match whisker_platform::pet_profile::try_open_with_override(&view) {
            Some(r) => r,
            None => open_native_pet_profile(&view),
        };
        self.modal_time += opened.elapsed();
        let patch = match res {
            Ok(Some(p)) => p,
            Ok(None) => return,
            Err(e) => {
                self.logger
                    .warn("profile", &format!("打开我的猫咪档案失败：{e}"));
                return;
            }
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

    /// 汇总最近 7 天脱敏焦点记录并生成专注活跃微条（零窗口标题/应用名/路径）。
    fn recent_focus_week_bar(&mut self, now: whisker_core::time::MonoMs) -> String {
        let offset = self.local_offset(now);
        let (today, _) = whisker_core::time::local_parts(self.clock.unix(), offset);
        let mut spans = Vec::new();
        let opened_log = if self.usage_log.is_none() {
            let dir = self.dirs.shared_dir().join("usage");
            if dir.exists() {
                crate::usage_log::UsageLog::open(dir).ok()
            } else {
                None
            }
        } else {
            None
        };
        let log_ref = self.usage_log.as_ref().or(opened_log.as_ref());
        if let Some(log) = log_ref {
            for delta in 0..7u32 {
                let day = whisker_core::time::LocalDay(today.0.saturating_sub(delta));
                if let Ok((day_spans, _)) = log.read(day) {
                    spans.extend(day_spans);
                }
            }
        }
        crate::usage_summary::build_focus_week_bar(&spans, today, offset).bar_text
    }

    fn current_memory_notes(&self) -> Vec<String> {
        match self.brain.as_ref() {
            Some(brain) => brain.memory.notes.clone(),
            None => self.memory_without_brain.notes.clone(),
        }
    }

    fn apply_memory_patch(&mut self, added: &[String], removed: &[String]) -> bool {
        if added.is_empty() && removed.is_empty() {
            return false;
        }
        let memory = match self.brain.as_mut() {
            Some(brain) => &mut brain.memory,
            None => &mut self.memory_without_brain,
        };
        let before = memory.notes.clone();
        if !removed.is_empty() {
            memory
                .notes
                .retain(|entry| !removed.iter().any(|target| target == entry));
        }
        for note in added {
            memory.remember(note);
        }
        memory.notes != before
    }

    /// 打开「今日便签」迷你桌面便签浮窗：按日归档、落盘 `sticky_notes.json` 并在新完成目标时触发猫咪轻快庆贺气泡。
    pub(in crate::runtime) fn open_sticky_notes(&mut self) {
        let now = self.clock.mono();
        let offset = self.local_offset(now);
        let (today, _) = whisker_core::time::local_parts(self.clock.unix(), offset);
        let path = self.dirs.home.join("sticky_notes.json");
        let mut before = load_sticky_notes(&path, today);
        let rolled = before.rollover_to(today);
        if rolled {
            let _ = save_sticky_notes(&path, &before);
        }
        let opened = std::time::Instant::now();
        let res = match whisker_platform::sticky_notes::try_open_with_override(&before) {
            Some(r) => r,
            None => open_native_sticky_notes(&before),
        };
        self.modal_time += opened.elapsed();
        let updated = match res {
            Ok(Some(list)) => list,
            Ok(None) => return,
            Err(e) => {
                self.logger
                    .warn("sticky_notes", &format!("打开今日便签失败：{e}"));
                return;
            }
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

    /// 估算累计陪伴天数：优先取最早的匿名使用日志日期到今日（含当天），无日志时回退档案文件时间或 1 天。
    fn estimate_companion_days(&mut self, now: whisker_core::time::MonoMs) -> u32 {
        let offset = self.local_offset(now);
        let (today, _) = whisker_core::time::local_parts(self.clock.unix(), offset);
        let today_day = i64::from(today.0);
        let usage_dir = self.dirs.shared_dir().join("usage");
        let earliest = std::fs::read_dir(&usage_dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name();
                let stem = name.to_str()?.strip_suffix(".jsonl")?;
                parse_ymd_days(stem)
            })
            .min();
        if let Some(first_day) = earliest {
            return (today_day.saturating_sub(first_day) + 1).max(1) as u32;
        }
        if let Ok(meta) = std::fs::metadata(&self.profile_path)
            && let Ok(ts) = meta.created().or_else(|_| meta.modified())
            && let Ok(dur) = ts.duration_since(std::time::UNIX_EPOCH)
        {
            let first_ms = whisker_core::time::UnixMs(dur.as_millis() as u64);
            let (first_day, _) = whisker_core::time::local_parts(first_ms, offset);
            return (today_day.saturating_sub(i64::from(first_day.0)) + 1).max(1) as u32;
        }
        1
    }
}

fn load_sticky_notes(
    path: &std::path::Path,
    today: whisker_core::time::LocalDay,
) -> whisker_platform::sticky_notes::StickyNoteList {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return whisker_platform::sticky_notes::StickyNoteList::new(today);
    };
    whisker_platform::sticky_notes::StickyNoteList::from_json(&raw, today)
        .unwrap_or_else(|_| whisker_platform::sticky_notes::StickyNoteList::new(today))
}

fn save_sticky_notes(
    path: &std::path::Path,
    list: &whisker_platform::sticky_notes::StickyNoteList,
) -> io::Result<()> {
    crate::settings::atomic_write(path, list.to_json().as_bytes())
}

fn parse_ymd_days(stem: &str) -> Option<i64> {
    let mut parts = stem.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant civil-from-days 逆算法，与 `whisker_core::time::local_parts` 同以 1970-01-01 为 0。
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let mp = u64::from(if m > 2 { m - 3 } else { m + 9 });
    let doy = (153 * mp + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe as i64 - 719_468)
}

#[cfg(windows)]
fn open_native_pet_profile(
    view: &whisker_platform::pet_profile::PetProfileView,
) -> io::Result<Option<whisker_platform::pet_profile::PetProfilePatch>> {
    whisker_platform_win::pet_profile_dialog::show(view)
}

#[cfg(not(windows))]
fn open_native_pet_profile(
    _view: &whisker_platform::pet_profile::PetProfileView,
) -> io::Result<Option<whisker_platform::pet_profile::PetProfilePatch>> {
    Ok(None)
}

#[cfg(windows)]
fn open_native_sticky_notes(
    list: &whisker_platform::sticky_notes::StickyNoteList,
) -> io::Result<Option<whisker_platform::sticky_notes::StickyNoteList>> {
    whisker_platform_win::sticky_notes_window::show(list)
}

#[cfg(not(windows))]
fn open_native_sticky_notes(
    _list: &whisker_platform::sticky_notes::StickyNoteList,
) -> io::Result<Option<whisker_platform::sticky_notes::StickyNoteList>> {
    Ok(None)
}
