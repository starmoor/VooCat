//! 设置面板快照组装与提醒表变更落盘辅助。

use std::path::Path;

use whisker_core::paths::{AppDirs, current_exe_dir, probe_dir_writable};
use whisker_platform::{
    platform::Platform,
    settings::{ReminderView, SettingsPatch, SettingsView},
};

use super::AppSettings;

/// 组装设置面板需要的完整当前状态快照。
pub fn build_view(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current_settings: &AppSettings,
    current_id: &str,
) -> SettingsView {
    let env_override = AppDirs::is_env_override();
    let exe_dir = (!env_override).then(current_exe_dir).flatten();
    let exe_writable = exe_dir.as_deref().is_some_and(probe_dir_writable);
    build_view_with_env(
        dirs,
        platform,
        current_settings,
        current_id,
        exe_dir.as_deref(),
        env_override,
        exe_writable,
    )
}

pub(super) fn build_view_with_env(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current_settings: &AppSettings,
    current_id: &str,
    exe_dir: Option<&Path>,
    data_dir_overridden: bool,
    data_dir_writable: bool,
) -> SettingsView {
    let raw_llm = crate::llm_config::load_raw(dirs).unwrap_or_default();
    let llm_has_key = crate::llm_config::has_configured_key(&raw_llm);
    let llm_enabled = raw_llm.enabled.unwrap_or(llm_has_key);
    let llm_provider = if raw_llm.provider.trim().is_empty() {
        "deepseek".to_string()
    } else {
        raw_llm.provider.clone()
    };
    let autostart = platform.autostart_status().unwrap_or(false);
    let reminders_path = dirs.config_dir().join("reminders.json");
    let reminders = crate::reminders::load(&reminders_path)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| {
            let window = entry.view_window();
            ReminderView {
                id: entry.id,
                text: entry.text,
                every_minutes: (entry.every_ms / 60_000).max(1),
                window,
            }
        })
        .collect();
    let instances = crate::instances::list_instances(dirs, Some(current_id));
    let pending_data_dir = if data_dir_overridden {
        None
    } else {
        exe_dir.and_then(|exe| crate::data_dir::pending_pointer(exe, &dirs.home))
    };
    SettingsView {
        llm_enabled,
        llm_provider,
        llm_model: raw_llm.model.unwrap_or_default(),
        llm_base_url: raw_llm.base_url.unwrap_or_default(),
        llm_has_key,
        volume: current_settings.volume,
        muted: current_settings.muted,
        autostart,
        wander: current_settings.wander,
        do_not_disturb: current_settings.do_not_disturb,
        gaze_mode: current_settings.gaze_mode,
        shadow_style: current_settings.shadow_style,
        data_dir: dirs.home.to_string_lossy().into_owned(),
        data_dir_overridden,
        data_dir_writable,
        pending_data_dir,
        reminders,
        instances,
    }
}

/// 按设置面板提交的增删清单更新 `<数据根>/config/reminders.json`（未删除项保留既有 `enabled`、`weekdays`、`snooze_until_ms` 及触发状态）。
pub(super) fn apply_reminders_patch(dirs: &AppDirs, patch: &SettingsPatch) -> Result<(), String> {
    let reminders_path = dirs.config_dir().join("reminders.json");
    crate::reminders::update(&reminders_path, |entries| {
        if !patch.remove_reminder_ids.is_empty() {
            entries.retain(|e| !patch.remove_reminder_ids.iter().any(|id| id == &e.id));
        }
        for item in &patch.add_reminders {
            let text = crate::reminders::clean_text(&item.text);
            if text.is_empty() {
                continue;
            }
            let id = crate::reminders::fresh_id(entries);
            match whisker_platform::settings::parse_new_reminder_kind(item) {
                whisker_platform::settings::ReminderKind::Daily { at } => {
                    if crate::reminders::parse_clock(&at).is_some() {
                        entries.push(crate::reminders::ReminderEntry::new_daily(id, text, at));
                    }
                }
                whisker_platform::settings::ReminderKind::Once {
                    label,
                    at_unix_ms,
                    done,
                } => {
                    if at_unix_ms > 0 {
                        entries.push(crate::reminders::ReminderEntry::new_once(
                            id, text, at_unix_ms, label, done,
                        ));
                    }
                }
                whisker_platform::settings::ReminderKind::Interval { every_minutes, .. } => {
                    if !(1..=1440).contains(&every_minutes) {
                        continue;
                    }
                    let (from, to) = match (&item.from, &item.to) {
                        (Some(f), Some(t))
                            if crate::reminders::parse_clock(f).is_some()
                                && crate::reminders::parse_clock(t).is_some() =>
                        {
                            (Some(f.clone()), Some(t.clone()))
                        }
                        _ => (None, None),
                    };
                    entries.push(crate::reminders::ReminderEntry::new_interval(
                        id,
                        text,
                        every_minutes * 60_000,
                        from,
                        to,
                    ));
                }
            }
        }
        Ok(())
    })
    .map_err(|e| format!("更新定时提醒失败：{e}"))
}
