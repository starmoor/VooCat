//! 设置面板保存提交、非关键项即时生效采集、模型供应商归一化与数据目录比较逻辑。

use whisker_core::{behavior::WanderFrequency, event::WeatherKind};
use whisker_platform::settings::{
    LiveSettingsPatch, PET_SCALE_PCT_DEFAULT, SettingsPatch, WeatherModeSetting,
    parse_pomodoro_minutes, push_live_patch, resolve_provider, same_data_dir,
    sanitize_pet_scale_pct, validate_bedtime_input,
};
use whisker_render::{AccessoryKind, AccessorySet};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{segmented, slider},
};

use super::controls::{
    AMBIENT_SOUNDS, BUBBLE_SKINS, PAGE_FOCUS_REM, WEATHER_KINDS, sync_page_visibility,
};
use super::{
    CB_GETCURSEL_MSG, ID_ACC_GLASSES, ID_ACC_STAR_CLIP, ID_ACC_STRAW_HAT, ID_ACCESSORY,
    ID_AMBIENT_FOLLOW_POMO, ID_AMBIENT_SOUND, ID_AMBIENT_VOL, ID_AUTOSTART, ID_BEDTIME,
    ID_BEDTIME_HINT, ID_BUBBLE_SKIN, ID_DND, ID_LLM_BASE_URL, ID_LLM_ENABLED, ID_LLM_KEY,
    ID_LLM_MODEL, ID_LLM_PROVIDER, ID_MOONLIGHT_TINT, ID_MUTED, ID_PET_SCALE, ID_POMO_BREAK,
    ID_POMO_FOCUS, ID_SHADOW_STYLE, ID_SHOW_DEBUG_MENU, ID_UI_COLOR_MODE, ID_UI_THEME, ID_VOLUME,
    ID_WANDER, ID_WEATHER_CITY, ID_WEATHER_MANUAL, ID_WEATHER_MODE, ReminderSlot, is_checked,
    read_text, with_active,
};

unsafe fn combo_sel(hwnd: HWND, id: i32) -> usize {
    unsafe { crate::settings_dialog::get_ctrl(hwnd, id) }
        .map(|ctrl| unsafe { SendMessageW(ctrl, CB_GETCURSEL_MSG, None, None).0 })
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0)
}

const DEFAULT_POMODORO_FOCUS_MINS: u16 = 25;
const DEFAULT_POMODORO_BREAK_MINS: u16 = 5;

/// 从当前设置窗口读取所有非关键项（外观、小猫大小、配饰、微天气、声音、行为、专注预设、调试菜单）快照。
unsafe fn collect_live_patch(hwnd: HWND) -> LiveSettingsPatch {
    let volume = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_VOLUME) }
        .map(|ctrl| unsafe { slider::get_value(ctrl) }.clamp(0, 100) as u8)
        .unwrap_or(80);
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
    let pet_scale_raw = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_PET_SCALE) }
        .map(|ctrl| unsafe { slider::get_value(ctrl) })
        .unwrap_or(i32::from(PET_SCALE_PCT_DEFAULT));
    let pet_scale_pct = sanitize_pet_scale_pct(pet_scale_raw.clamp(0, i32::from(u16::MAX)) as u16);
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
    let ambient_volume = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_AMBIENT_VOL) }
        .map(|ctrl| unsafe { slider::get_value(ctrl) }.clamp(10, 100) as u8)
        .unwrap_or(60);
    let ambient_follow_pomodoro = unsafe { is_checked(hwnd, ID_AMBIENT_FOLLOW_POMO) };
    let show_debug_menu = unsafe { is_checked(hwnd, ID_SHOW_DEBUG_MENU) };
    let ui_theme = {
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
    };

    LiveSettingsPatch {
        volume,
        muted,
        autostart,
        wander,
        do_not_disturb,
        shadow_style,
        pomodoro_focus_mins,
        pomodoro_break_mins,
        accessory,
        bubble_skin,
        moonlight_tint,
        ui_theme,
        pet_scale_pct,
        weather_mode,
        weather_manual,
        weather_city,
        ambient_sound,
        ambient_volume,
        ambient_follow_pomodoro,
        show_debug_menu,
    }
}

/// 将当前面板中的非关键项变更推送给主循环即时生效并静默落盘。
pub(super) unsafe fn emit_live_patch(hwnd: HWND) {
    let patch = unsafe { collect_live_patch(hwnd) };
    push_live_patch(patch);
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
    let live = unsafe { collect_live_patch(hwnd) };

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
            volume: live.volume,
            muted: live.muted,
            autostart: live.autostart,
            wander: live.wander,
            do_not_disturb: live.do_not_disturb,
            gaze_mode: state.gaze_mode,
            shadow_style: live.shadow_style,
            pomodoro_focus_mins: live.pomodoro_focus_mins,
            pomodoro_break_mins: live.pomodoro_break_mins,
            accessory: live.accessory,
            bubble_skin: live.bubble_skin,
            moonlight_tint: live.moonlight_tint,
            ui_theme: live.ui_theme,
            pet_scale_pct: live.pet_scale_pct,
            weather_mode: live.weather_mode,
            weather_manual: live.weather_manual,
            weather_city: live.weather_city,
            ambient_sound: live.ambient_sound,
            ambient_volume: live.ambient_volume,
            ambient_follow_pomodoro: live.ambient_follow_pomodoro,
            show_debug_menu: live.show_debug_menu,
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
