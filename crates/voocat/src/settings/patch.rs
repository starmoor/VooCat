//! 设置面板变更补丁应用：汇总设置、大模型配置、开机自启、数据目录指针与提醒增删结果。

use std::{io, path::Path};

use whisker_core::paths::{AppDirs, current_exe_dir};
use whisker_platform::{
    platform::Platform,
    settings::{LiveSettingsPatch, SettingsPatch},
};

use super::{AppSettings, load, path, save, view};

/// 设置面板变更应用后的汇总结果。
#[derive(Debug, Default)]
pub struct ApplyOutcome {
    pub settings: AppSettings,
    pub llm_changed: bool,
    pub reminders_changed: bool,
    pub data_dir_saved: bool,
    pub warnings: Vec<String>,
}

/// 把设置面板返回的变更集落盘，返回需要运行时热重载或执行的后续信号。
/// 单项失败记进 warnings，不阻止其余已确认项生效。
pub fn apply_patch(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current: &AppSettings,
    patch: &SettingsPatch,
) -> ApplyOutcome {
    let env_override = patch.data_dir.is_some() && AppDirs::is_env_override();
    let exe_dir = (patch.data_dir.is_some() && !env_override)
        .then(current_exe_dir)
        .flatten();
    apply_patch_with_env(
        dirs,
        platform,
        current,
        patch,
        exe_dir.as_deref(),
        env_override,
    )
}

pub(super) fn apply_patch_with_env(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current: &AppSettings,
    patch: &SettingsPatch,
    exe_dir: Option<&Path>,
    env_override: bool,
) -> ApplyOutcome {
    let mut load_warning = None;
    let existing = match load(dirs) {
        Ok(s) => s,
        Err(e) => {
            let kept = if e.kind() == io::ErrorKind::InvalidData {
                let msg = crate::crash::quarantine_broken(&path(dirs));
                format!("；{msg}")
            } else {
                String::new()
            };
            load_warning = Some(format!(
                "读取既有设置失败，窗顶地形沿用当前内存值：{e}{kept}"
            ));
            current.clone()
        }
    };
    let accessory_set =
        super::parse_accessory_set(&patch.accessory).unwrap_or_else(|| existing.accessory_set());
    let accessory = accessory_set.to_csv();
    let accessories = accessory_set.to_keys();
    let bubble_skin = super::parse_bubble_skin_setting(&patch.bubble_skin)
        .map_or_else(|| existing.bubble_skin.clone(), |k| k.as_str().to_string());
    let ui_theme = super::appearance::parse_ui_theme_setting(&patch.ui_theme)
        .map_or_else(|| existing.ui_theme.clone(), str::to_string);
    let ambient_sound =
        super::AmbientSoundSetting::parse(&patch.ambient_sound).unwrap_or(existing.ambient_sound);
    let mut outcome = ApplyOutcome {
        settings: AppSettings {
            volume: patch.volume.min(100),
            muted: patch.muted,
            wander: patch.wander,
            window_terrain: existing.window_terrain,
            do_not_disturb: patch.do_not_disturb,
            gaze_mode: existing.gaze_mode,
            shadow_style: patch.shadow_style,
            pomodoro_focus_mins: super::clamp_pomodoro_minutes(patch.pomodoro_focus_mins),
            pomodoro_break_mins: super::clamp_pomodoro_minutes(patch.pomodoro_break_mins),
            personality_clinginess: existing.personality_clinginess,
            personality_tsundere: existing.personality_tsundere,
            personality_chattiness: existing.personality_chattiness,
            ambient_sound,
            ambient_volume: super::clamp_ambient_volume(patch.ambient_volume),
            ambient_follow_pomodoro: patch.ambient_follow_pomodoro,
            off_work_hhmm: existing.off_work_hhmm,
            bedtime_hhmm: existing.bedtime_hhmm,
            accessory,
            accessories,
            bubble_skin,
            moonlight_tint: patch.moonlight_tint,
            ui_theme,
            pet_scale_pct: whisker_platform::settings::sanitize_pet_scale_pct(patch.pet_scale_pct),
            weather_mode: patch.weather_mode,
            weather_manual: patch.weather_manual,
            weather_city: whisker_platform::settings::normalize_weather_city(&patch.weather_city),
            show_debug_menu: patch.show_debug_menu,
        },
        ..Default::default()
    };
    if let Some(w) = load_warning {
        outcome.warnings.push(w);
    }

    if let Err(e) = save(dirs, &outcome.settings) {
        outcome.warnings.push(format!("保存应用设置失败：{e}"));
    }

    let llm_cfg = crate::llm_config::LlmConfig {
        enabled: Some(patch.llm_enabled),
        provider: patch.llm_provider.clone(),
        model: (!patch.llm_model.trim().is_empty()).then(|| patch.llm_model.trim().to_string()),
        api_key: patch.llm_api_key.clone(),
        base_url: (!patch.llm_base_url.trim().is_empty())
            .then(|| patch.llm_base_url.trim().to_string()),
    };
    match crate::llm_config::save(dirs, &llm_cfg, true) {
        Ok(()) => outcome.llm_changed = true,
        Err(e) => outcome.warnings.push(format!("保存大模型配置失败：{e}")),
    }

    if let Err(e) = platform.set_autostart(patch.autostart) {
        outcome.warnings.push(format!("更新开机自启失败：{e}"));
    }

    if let Some(raw_dir) = patch.data_dir.as_deref() {
        if env_override {
            outcome
                .warnings
                .push("当前受环境变量 VOOCAT_HOME 覆盖，未保存自定义数据目录".to_string());
        } else if let Some(exe) = exe_dir {
            match crate::data_dir::save_pointer(exe, raw_dir) {
                Ok(_) => outcome.data_dir_saved = true,
                Err(e) => outcome.warnings.push(format!("保存数据目录设置失败：{e}")),
            }
        } else {
            outcome
                .warnings
                .push("无法定位程序所在目录，未保存自定义数据目录".to_string());
        }
    }

    if !patch.add_reminders.is_empty()
        || !patch.remove_reminder_ids.is_empty()
        || !patch.set_reminder_enabled.is_empty()
        || patch.prune_done_reminders
    {
        match view::apply_reminders_patch(dirs, patch) {
            Ok(()) => outcome.reminders_changed = true,
            Err(w) => outcome.warnings.push(w),
        }
    }

    outcome
}

/// 将设置面板非关键项的即时变更合并到当前配置并静默落盘（不触碰大模型配置、数据目录与提醒表）。
pub fn apply_live_patch(
    dirs: &AppDirs,
    platform: &dyn Platform,
    current: &AppSettings,
    live: &LiveSettingsPatch,
) -> (AppSettings, Vec<String>) {
    let mut warnings = Vec::new();
    let accessory_set =
        super::parse_accessory_set(&live.accessory).unwrap_or_else(|| current.accessory_set());
    let bubble_skin = super::parse_bubble_skin_setting(&live.bubble_skin)
        .map_or_else(|| current.bubble_skin.clone(), |k| k.as_str().to_string());
    let ui_theme = super::appearance::parse_ui_theme_setting(&live.ui_theme)
        .map_or_else(|| current.ui_theme.clone(), str::to_string);
    let ambient_sound =
        super::AmbientSoundSetting::parse(&live.ambient_sound).unwrap_or(current.ambient_sound);
    let next = AppSettings {
        volume: live.volume.min(100),
        muted: live.muted,
        wander: live.wander,
        do_not_disturb: live.do_not_disturb,
        shadow_style: live.shadow_style,
        pomodoro_focus_mins: super::clamp_pomodoro_minutes(live.pomodoro_focus_mins),
        pomodoro_break_mins: super::clamp_pomodoro_minutes(live.pomodoro_break_mins),
        ambient_sound,
        ambient_volume: super::clamp_ambient_volume(live.ambient_volume),
        ambient_follow_pomodoro: live.ambient_follow_pomodoro,
        accessory: accessory_set.to_csv(),
        accessories: accessory_set.to_keys(),
        bubble_skin,
        moonlight_tint: live.moonlight_tint,
        ui_theme,
        pet_scale_pct: whisker_platform::settings::sanitize_pet_scale_pct(live.pet_scale_pct),
        weather_mode: live.weather_mode,
        weather_manual: live.weather_manual,
        weather_city: whisker_platform::settings::normalize_weather_city(&live.weather_city),
        show_debug_menu: live.show_debug_menu,
        ..current.clone()
    };
    if next != *current
        && let Err(e) = save(dirs, &next)
    {
        warnings.push(format!("保存即时设置失败：{e}"));
    }
    if platform.autostart_status().ok() != Some(live.autostart)
        && let Err(e) = platform.set_autostart(live.autostart)
    {
        warnings.push(format!("更新开机自启失败：{e}"));
    }
    (next, warnings)
}

/// 校验并应用单个 `ui_theme` 预设补丁（非法值返回 `InvalidInput` 且不修改原值）。
#[cfg(test)]
pub(super) fn apply_ui_theme_patch(settings: &mut AppSettings, raw: &str) -> io::Result<String> {
    let normalized =
        super::appearance::normalize_ui_theme_or_err(raw, io::ErrorKind::InvalidInput, "")?;
    settings.ui_theme = normalized.clone();
    Ok(normalized)
}
