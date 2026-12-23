//! 设置面板保存提交、模型供应商归一化与数据目录比较逻辑。

use whisker_core::{behavior::WanderFrequency, event::WeatherKind};
use whisker_platform::settings::{SettingsPatch, WeatherModeSetting};
use whisker_render::{AccessoryKind, AccessorySet};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{to_wide, ui::segmented};

use super::controls::{
    AMBIENT_SOUNDS, BUBBLE_SKINS, PAGE_FOCUS_REM, WEATHER_KINDS, sync_page_visibility,
};
use super::focus_rem::validate_bedtime_input;
use super::{
    CB_GETCURSEL_MSG, ID_ACC_GLASSES, ID_ACC_STAR_CLIP, ID_ACC_STRAW_HAT, ID_ACCESSORY,
    ID_AMBIENT_FOLLOW_POMO, ID_AMBIENT_SOUND, ID_AMBIENT_VOL, ID_AUTOSTART, ID_BEDTIME,
    ID_BEDTIME_HINT, ID_BUBBLE_SKIN, ID_DND, ID_LLM_BASE_URL, ID_LLM_ENABLED, ID_LLM_KEY,
    ID_LLM_MODEL, ID_LLM_PROVIDER, ID_MOONLIGHT_TINT, ID_MUTED, ID_POMO_BREAK, ID_POMO_FOCUS,
    ID_SHADOW_STYLE, ID_SHOW_DEBUG_MENU, ID_UI_COLOR_MODE, ID_UI_THEME, ID_VOLUME, ID_WANDER,
    ID_WEATHER_CITY, ID_WEATHER_MANUAL, ID_WEATHER_MODE, ReminderSlot, is_checked, read_text,
    with_active,
};

unsafe fn combo_sel(hwnd: HWND, id: i32) -> usize {
    unsafe { crate::settings_dialog::get_ctrl(hwnd, id) }
        .map(|ctrl| unsafe { SendMessageW(ctrl, CB_GETCURSEL_MSG, None, None).0 })
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0)
}

const DEFAULT_POMODORO_FOCUS_MINS: u16 = 25;
const DEFAULT_POMODORO_BREAK_MINS: u16 = 5;

fn parse_pomodoro_minutes(raw: &str, default_mins: u16) -> u16 {
    raw.trim().parse::<u16>().unwrap_or(default_mins).clamp(
        whisker_core::pomodoro::MIN_MINUTES,
        whisker_core::pomodoro::MAX_MINUTES,
    )
}

pub(super) unsafe fn handle_save(hwnd: HWND) {
    let bedtime_raw = unsafe { read_text(hwnd, ID_BEDTIME) };
    let bedtime_hhmm = match validate_bedtime_input(&bedtime_raw) {
        Ok(val) => val,
        Err(msg) => {
            let need_switch = with_active(|s| {
                s.bedtime_hint_is_error = true;
                if s.active_page != PAGE_FOCUS_REM {
                    s.active_page = PAGE_FOCUS_REM;
                    Some(s.rem_mode)
                } else {
                    None
                }
            })
            .flatten();
            if let Some(rem_mode) = need_switch {
                unsafe { sync_page_visibility(hwnd, PAGE_FOCUS_REM, rem_mode) };
            }
            if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_BEDTIME_HINT) } {
                let w = to_wide(msg);
                unsafe {
                    let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                    let _ = InvalidateRect(Some(ctrl), None, true);
                }
            }
            return;
        }
    };
    whisker_platform::settings::set_new_bedtime_hhmm(bedtime_hhmm);
    if let Err(err) = unsafe { super::handlers::save_update_config(hwnd) } {
        let need_switch = with_active(|s| {
            if s.active_page != super::controls::PAGE_UPDATE {
                s.active_page = super::controls::PAGE_UPDATE;
                Some(s.rem_mode)
            } else {
                None
            }
        })
        .flatten();
        if let Some(rem_mode) = need_switch {
            unsafe { sync_page_visibility(hwnd, super::controls::PAGE_UPDATE, rem_mode) };
        }
        if let Some(ctrl) =
            unsafe { crate::settings_dialog::get_ctrl(hwnd, super::ID_UPDATE_STATUS) }
        {
            let w = to_wide(&format!("更新链接无效：{err}"));
            unsafe {
                let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
                let _ = InvalidateRect(Some(ctrl), None, true);
            }
        }
        return;
    }

    let llm_enabled = unsafe { is_checked(hwnd, ID_LLM_ENABLED) };
    let provider_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_LLM_PROVIDER) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(0);
    let llm_model = unsafe { read_text(hwnd, ID_LLM_MODEL) };
    let llm_base_url = unsafe { read_text(hwnd, ID_LLM_BASE_URL) };
    let key = unsafe { read_text(hwnd, ID_LLM_KEY) };
    let llm_api_key = (!key.is_empty()).then_some(key);
    let volume = unsafe { read_text(hwnd, ID_VOLUME) }
        .parse::<u16>()
        .unwrap_or(80)
        .min(100) as u8;
    let muted = unsafe { is_checked(hwnd, ID_MUTED) };
    let autostart = unsafe { is_checked(hwnd, ID_AUTOSTART) };
    let do_not_disturb = unsafe { is_checked(hwnd, ID_DND) };
    let wander_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_WANDER) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(1);
    let wander = match wander_idx {
        0 => WanderFrequency::Off,
        2 => WanderFrequency::Normal,
        _ => WanderFrequency::Rare,
    };
    let shadow_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_SHADOW_STYLE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(0);
    let shadow_style = if shadow_idx == 1 {
        whisker_platform::settings::ShadowStyleSetting::NeutralHalo
    } else {
        whisker_platform::settings::ShadowStyleSetting::Dark
    };
    let pomodoro_focus_mins = parse_pomodoro_minutes(
        &unsafe { read_text(hwnd, ID_POMO_FOCUS) },
        DEFAULT_POMODORO_FOCUS_MINS,
    );
    let pomodoro_break_mins = parse_pomodoro_minutes(
        &unsafe { read_text(hwnd, ID_POMO_BREAK) },
        DEFAULT_POMODORO_BREAK_MINS,
    );
    let bubble_idx = unsafe { combo_sel(hwnd, ID_BUBBLE_SKIN) };
    let bubble_skin = BUBBLE_SKINS
        .get(bubble_idx)
        .copied()
        .unwrap_or("default")
        .to_string();
    let moonlight_tint = unsafe { is_checked(hwnd, ID_MOONLIGHT_TINT) };
    let neck_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_ACCESSORY) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(0);
    let mut acc_set = match neck_idx {
        1 => AccessorySet::from_single(AccessoryKind::Bowtie),
        2 => AccessorySet::from_single(AccessoryKind::Scarf),
        _ => AccessorySet::EMPTY,
    };
    if unsafe { is_checked(hwnd, ID_ACC_STRAW_HAT) } {
        acc_set = acc_set.equip(AccessoryKind::StrawHat);
    }
    if unsafe { is_checked(hwnd, ID_ACC_STAR_CLIP) } {
        acc_set = acc_set.equip(AccessoryKind::StarClip);
    }
    if unsafe { is_checked(hwnd, ID_ACC_GLASSES) } {
        acc_set = acc_set.equip(AccessoryKind::Glasses);
    }
    let accessory = acc_set.to_csv();
    let weather_mode_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_WEATHER_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(0);
    let weather_mode = WeatherModeSetting::from_index(weather_mode_idx);
    let weather_manual_idx = unsafe { combo_sel(hwnd, ID_WEATHER_MANUAL) };
    let weather_manual = WEATHER_KINDS
        .get(weather_manual_idx)
        .copied()
        .unwrap_or(WeatherKind::Clear);
    let weather_city = whisker_platform::settings::normalize_weather_city(&unsafe {
        read_text(hwnd, ID_WEATHER_CITY)
    });
    let ambient_idx = unsafe { combo_sel(hwnd, ID_AMBIENT_SOUND) };
    let ambient_sound = AMBIENT_SOUNDS
        .get(ambient_idx)
        .copied()
        .unwrap_or("off")
        .to_string();
    let ambient_volume = unsafe { read_text(hwnd, ID_AMBIENT_VOL) }
        .parse::<u16>()
        .unwrap_or(60)
        .clamp(10, 100) as u8;
    let ambient_follow_pomodoro = unsafe { is_checked(hwnd, ID_AMBIENT_FOLLOW_POMO) };
    let show_debug_menu = unsafe { is_checked(hwnd, ID_SHOW_DEBUG_MENU) };

    let _ = with_active(|state| {
        let baseline = state
            .initial_pending_data_dir
            .as_deref()
            .unwrap_or(&state.current_data_dir);
        let data_dir = if !state.data_dir_overridden && state.data_dir_writable {
            state
                .pending_data_dir
                .take()
                .filter(|p| !p.trim().is_empty() && !same_data_dir(p, baseline))
        } else {
            None
        };
        let llm_provider = resolve_provider(provider_idx, &state.initial_llm_provider);
        let add_reminders = std::mem::take(&mut state.reminders)
            .into_iter()
            .filter_map(|item| match item {
                ReminderSlot::Added(rem) => Some(rem),
                ReminderSlot::Existing(_) => None,
            })
            .collect();
        state.saved = Some(SettingsPatch {
            llm_enabled,
            llm_provider,
            llm_model,
            llm_base_url,
            llm_api_key,
            volume,
            muted,
            autostart,
            wander,
            do_not_disturb,
            gaze_mode: state.gaze_mode,
            shadow_style,
            pomodoro_focus_mins,
            pomodoro_break_mins,
            accessory,
            bubble_skin,
            moonlight_tint,
            ui_theme: {
                let mode_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_UI_COLOR_MODE) }
                    .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
                    .unwrap_or(0);
                let style_idx = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_UI_THEME) }
                    .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
                    .unwrap_or(0);
                let mode = whisker_render::ui::ColorMode::ALL
                    .get(mode_idx)
                    .copied()
                    .unwrap_or(whisker_render::ui::ColorMode::System);
                let style = whisker_render::ui::ThemeStyle::ALL
                    .get(style_idx)
                    .copied()
                    .unwrap_or(whisker_render::ui::ThemeStyle::Modern);
                whisker_render::ui::UiThemeSpec::new(style, mode)
                    .as_str()
                    .to_string()
            },
            weather_mode,
            weather_manual,
            weather_city,
            ambient_sound,
            ambient_volume,
            ambient_follow_pomodoro,
            show_debug_menu,
            data_dir,
            add_reminders,
            remove_reminder_ids: std::mem::take(&mut state.remove_reminder_ids),
            set_reminder_enabled: std::mem::take(&mut state.set_reminder_enabled),
            prune_done_reminders: state.prune_done_reminders,
            start_new_instance: state.start_new_instance,
            stop_instance_ids: std::mem::take(&mut state.stop_instance_ids),
        });
        state.done = true;
    });
}

fn is_glm_alias(s: &str) -> bool {
    s.eq_ignore_ascii_case("glm")
        || s.eq_ignore_ascii_case("zhipu")
        || s.eq_ignore_ascii_case("bigmodel")
}

pub(in super::super) fn provider_index(provider: &str) -> usize {
    let trimmed = provider.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("deepseek") {
        0
    } else if is_glm_alias(trimmed) {
        1
    } else {
        2
    }
}

pub(in super::super) fn resolve_provider(idx: usize, initial: &str) -> String {
    let trimmed = initial.trim();
    match idx {
        0 => "deepseek".to_string(),
        1 => {
            if trimmed.eq_ignore_ascii_case("zhipu") || trimmed.eq_ignore_ascii_case("bigmodel") {
                trimmed.to_string()
            } else {
                "glm".to_string()
            }
        }
        _ => {
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("deepseek")
                && !is_glm_alias(trimmed)
            {
                trimmed.to_string()
            } else {
                "custom".to_string()
            }
        }
    }
}

fn normalize_data_dir(s: &str) -> String {
    let mut out = s.trim().replace('/', "\\");
    while out.len() > 1 && out.ends_with('\\') {
        let b = out.as_bytes();
        if b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            break;
        }
        out.pop();
    }
    out
}

pub(in super::super) fn same_data_dir(a: &str, b: &str) -> bool {
    normalize_data_dir(a).eq_ignore_ascii_case(&normalize_data_dir(b))
}

#[cfg(test)]
mod tests {
    use super::{parse_pomodoro_minutes, provider_index, resolve_provider, same_data_dir};

    #[test]
    fn parse_pomodoro_minutes_falls_back_and_clamps() {
        assert_eq!(parse_pomodoro_minutes("", 25), 25);
        assert_eq!(parse_pomodoro_minutes("  abc ", 5), 5);
        assert_eq!(parse_pomodoro_minutes("0", 25), 1);
        assert_eq!(parse_pomodoro_minutes("500", 5), 180);
        assert_eq!(parse_pomodoro_minutes(" 45 ", 25), 45);
    }

    #[test]
    fn same_data_dir_normalizes_slashes_case_and_drive_root() {
        assert!(same_data_dir(r" C:\Data\VooCat\ ", "c:/data/voocat"));
        assert!(same_data_dir(r"C:\\", r"c:/"));
        assert!(same_data_dir(r"D:\", r"d:\"));
        assert!(!same_data_dir(r"C:\", r"C:\a"));
        assert!(!same_data_dir(r"C:\a", r"D:\a"));
    }

    #[test]
    fn provider_roundtrip_preserves_custom_and_unknown() {
        assert_eq!(provider_index(""), 0);
        assert_eq!(provider_index("DeepSeek"), 0);
        assert_eq!(provider_index("glm"), 1);
        assert_eq!(provider_index("zhipu"), 1);
        assert_eq!(provider_index("BigModel"), 1);
        assert_eq!(provider_index("custom"), 2);
        assert_eq!(provider_index("openai-compat"), 2);
        assert_eq!(resolve_provider(2, "custom"), "custom");
        assert_eq!(resolve_provider(2, "openai-compat"), "openai-compat");
        assert_eq!(resolve_provider(2, "deepseek"), "custom");
        assert_eq!(resolve_provider(2, "glm"), "custom");
        assert_eq!(resolve_provider(2, "zhipu"), "custom");
        assert_eq!(resolve_provider(0, "custom"), "deepseek");
        assert_eq!(resolve_provider(1, "custom"), "glm");
        assert_eq!(resolve_provider(1, "zhipu"), "zhipu");
        assert_eq!(resolve_provider(1, "BigModel"), "BigModel");
    }
}
