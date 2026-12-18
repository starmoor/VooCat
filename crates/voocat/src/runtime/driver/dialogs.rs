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
        self.settings = outcome.settings;
        self.apply_world_settings();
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
}
