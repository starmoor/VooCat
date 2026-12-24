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

/// 构建设置面板快照所需的数据目录环境探测结果。
pub(super) struct ViewEnv<'a> {
    pub(super) exe_dir: Option<&'a Path>,
    pub(super) data_dir_overridden: bool,
    pub(super) data_dir_writable: bool,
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
    let now_unix_ms = crate::crash::unix_ms_now();
    let offset_secs = platform.local_offset_secs(whisker_core::time::UnixMs(now_unix_ms));
    build_view_at(
        dirs,
        platform,
        current_settings,
        current_id,
        ViewEnv {
            exe_dir,
            data_dir_overridden,
            data_dir_writable,
        },
        (now_unix_ms, offset_secs),
    )
}

pub(super) fn build_view_at(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current_settings: &AppSettings,
    current_id: &str,
    env: ViewEnv<'_>,
    now: (u64, i32),
) -> SettingsView {
    let (now_unix_ms, offset_secs) = now;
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
            let window = entry.view_window_at(now_unix_ms, offset_secs);
            let done = entry.to.as_deref() == Some("once:done");
            ReminderView {
                id: entry.id,
                text: entry.text,
                every_minutes: (entry.every_ms / 60_000).max(1),
                window,
                enabled: entry.enabled,
                weekdays: entry.weekdays,
                done,
            }
        })
        .collect();
    let instances = crate::instances::list_instances(dirs, Some(current_id));
    let pending_data_dir = if env.data_dir_overridden {
        None
    } else {
        env.exe_dir
            .and_then(|exe| crate::data_dir::pending_pointer(exe, &dirs.home))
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
        pomodoro_focus_mins: super::clamp_pomodoro_minutes(current_settings.pomodoro_focus_mins),
        pomodoro_break_mins: super::clamp_pomodoro_minutes(current_settings.pomodoro_break_mins),
        accessory: current_settings.accessory_set().to_csv(),
        bubble_skin: current_settings.bubble_skin_kind().as_str().to_string(),
        moonlight_tint: current_settings.moonlight_tint,
        ui_theme: super::appearance::parse_ui_theme_setting(&current_settings.ui_theme)
            .unwrap_or(super::appearance::DEFAULT_UI_THEME)
            .to_string(),
        pet_scale_pct: whisker_platform::settings::sanitize_pet_scale_pct(
            current_settings.pet_scale_pct,
        ),
        weather_mode: current_settings.weather_mode,
        weather_manual: current_settings.weather_manual,
        weather_city: current_settings.weather_city.clone(),
        ambient_sound: current_settings.ambient_sound.as_str().to_string(),
        ambient_volume: super::clamp_ambient_volume(current_settings.ambient_volume),
        ambient_follow_pomodoro: current_settings.ambient_follow_pomodoro,
        show_debug_menu: current_settings.show_debug_menu,
        data_dir: dirs.home.to_string_lossy().into_owned(),
        data_dir_overridden: env.data_dir_overridden,
        data_dir_writable: env.data_dir_writable,
        pending_data_dir,
        reminders,
        instances,
    }
}

/// 按设置面板提交的增删、清理与启停变更更新 `<数据根>/config/reminders.json`（未改动项保留既有 `enabled`、`weekdays`、`snooze_until_ms` 及触发状态）。
pub(super) fn apply_reminders_patch(dirs: &AppDirs, patch: &SettingsPatch) -> Result<(), String> {
    let reminders_path = dirs.config_dir().join("reminders.json");
    crate::reminders::update(&reminders_path, |entries| {
        if !patch.remove_reminder_ids.is_empty() {
            entries.retain(|e| !patch.remove_reminder_ids.iter().any(|id| id == &e.id));
        }
        if patch.prune_done_reminders {
            entries.retain(|e| e.to.as_deref() != Some("once:done"));
        }
        for (id, enabled) in &patch.set_reminder_enabled {
            if let Some(entry) = entries.iter_mut().find(|e| e.id == *id) {
                entry.enabled = *enabled;
            }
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
                        entries.push(
                            crate::reminders::ReminderEntry::new_daily(id, text, at)
                                .with_weekdays(item.weekdays.clone()),
                        );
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
