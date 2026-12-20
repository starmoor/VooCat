//! 设置面板 3 大分组卡片控件填充、外观/天气/白噪音分段映射与数据目录初始提示文案生成。

use whisker_core::event::WeatherKind;
use whisker_platform::settings::WeatherModeSetting;
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

use crate::ui::{SurfaceRole, segmented};

use super::super::*;
use super::{
    Builder, ES_READONLY_VAL, FontHandles, R_AMBIENT_VOL, R_BASE_URL, R_DATA_DIR, R_KEY, R_MODEL,
    R_MODEL_PICK, R_POMO_BREAK, R_POMO_FOCUS, R_VOLUME, R_WEATHER_CITY, SS_ENDELLIPSIS_VAL,
    SS_NOPREFIX_VAL, br,
};

pub(in crate::settings_dialog) const BUBBLE_SKINS: [&str; 3] =
    ["default", "warm-note", "starlight"];
pub(in crate::settings_dialog) const ACCESSORIES: [&str; 5] =
    ["none", "bowtie", "scarf", "straw-hat", "star-clip"];
pub(in crate::settings_dialog) const AMBIENT_SOUNDS: [&str; 5] =
    ["off", "purr", "rain", "sunbeam", "auto"];
pub(in crate::settings_dialog) const WEATHER_KINDS: [WeatherKind; 5] = [
    WeatherKind::Clear,
    WeatherKind::Sunbeam,
    WeatherKind::Rain,
    WeatherKind::Snow,
    WeatherKind::Leaves,
];

fn index_of_str(list: &[&str], value: &str) -> usize {
    list.iter()
        .position(|s| s.eq_ignore_ascii_case(value.trim()))
        .unwrap_or(0)
}

fn initial_data_dir_hint(view: &SettingsView) -> String {
    if view.data_dir_overridden {
        "受环境变量 VOOCAT_HOME 覆盖，暂不可更改".to_string()
    } else if !view.data_dir_writable {
        "程序目录不可写，暂不可保存自定义数据目录".to_string()
    } else if let Some(pending) = &view.pending_data_dir {
        format!("新目录已保存，下次重启生效：{pending}")
    } else {
        "修改后下次重启生效；保留旧数据请退出后手动复制".to_string()
    }
}

pub(in crate::settings_dialog) unsafe fn populate_controls(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &SettingsView,
) {
    let b = Builder {
        hwnd,
        inst,
        dpi,
        fonts,
    };
    let seg_fonts = (fonts.body, fonts.semibold);
    unsafe {
        // 1. 陪伴与行为（左上卡片）
        b.label(ID_SEC_COMPANION, "陪伴与行为", br(22, 8, 160, 18), true);
        b.label(ID_LBL_WANDER, "自主散步", br(28, 40, 56, 18), false);
        let wander_idx = match view.wander {
            WanderFrequency::Off => 0,
            WanderFrequency::Rare => 1,
            WanderFrequency::Normal => 2,
        };
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &[
                    WanderFrequency::Off.label(),
                    WanderFrequency::Rare.label(),
                    WanderFrequency::Normal.label(),
                ],
                selected: wander_idx,
                bg: SurfaceRole::Card,
                x: 88,
                y: 36,
                w: 200,
                h: 26,
                id: ID_WANDER,
            },
        );
        b.toggle(ID_DND, "免打扰", br(302, 36, 108, 26), view.do_not_disturb);
        b.toggle(
            ID_AUTOSTART,
            "开机自启",
            br(418, 36, 122, 26),
            view.autostart,
        );

        b.label(ID_LBL_POMO_FOCUS, "番茄钟 专注", br(28, 80, 68, 18), false);
        b.edit(
            ID_POMO_FOCUS,
            &view.pomodoro_focus_mins.to_string(),
            R_POMO_FOCUS,
            ES_NUMBER as u32,
            "25",
        );
        b.label(ID_UNIT_POMO_FOCUS, "分钟", br(152, 80, 28, 18), false);
        b.label(ID_LBL_POMO_BREAK, "休息", br(192, 80, 32, 18), false);
        b.edit(
            ID_POMO_BREAK,
            &view.pomodoro_break_mins.to_string(),
            R_POMO_BREAK,
            ES_NUMBER as u32,
            "5",
        );
        b.label(ID_UNIT_POMO_BREAK, "分钟", br(280, 80, 28, 18), false);
        b.label_with(
            ID_POMO_HINT,
            "范围 1–180 分",
            br(316, 80, 100, 18),
            fonts.caption,
            SS_NOPREFIX_VAL,
        );
        super::super::reminders::populate_reminders_card(&b, view);
        super::super::instances::populate_instances_card(&b, view);

        // 2. 外观、天气与声音（左下卡片）
        b.label(
            ID_SEC_APPEARANCE,
            "外观、天气与声音",
            br(22, 398, 160, 18),
            true,
        );
        b.label(ID_LBL_BUBBLE_SKIN, "气泡皮肤", br(28, 434, 56, 18), false);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["云朵默认", "暖杏便签", "星光柔和"],
                selected: index_of_str(&BUBBLE_SKINS, &view.bubble_skin),
                bg: SurfaceRole::Card,
                x: 88,
                y: 430,
                w: 240,
                h: 26,
                id: ID_BUBBLE_SKIN,
            },
        );
        b.toggle(
            ID_MOONLIGHT_TINT,
            "深夜月光柔化",
            br(342, 430, 198, 26),
            view.moonlight_tint,
        );

        b.label(ID_LBL_ACCESSORY, "小配饰", br(28, 476, 56, 18), false);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["无", "酒红领结", "暖绒围巾", "夏日草帽", "星光发夹"],
                selected: index_of_str(&ACCESSORIES, &view.accessory),
                bg: SurfaceRole::Card,
                x: 88,
                y: 472,
                w: 452,
                h: 26,
                id: ID_ACCESSORY,
            },
        );

        b.label(ID_LBL_SHADOW_STYLE, "窗后阴影", br(28, 518, 56, 18), false);
        let shadow_idx = usize::from(
            view.shadow_style == whisker_platform::settings::ShadowStyleSetting::NeutralHalo,
        );
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["经典暗影", "高对比描边"],
                selected: shadow_idx,
                bg: SurfaceRole::Card,
                x: 88,
                y: 514,
                w: 184,
                h: 26,
                id: ID_SHADOW_STYLE,
            },
        );
        b.label(ID_LBL_WEATHER_MODE, "微天气", br(284, 518, 56, 18), false);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &[
                    WeatherModeSetting::Off.label(),
                    WeatherModeSetting::Manual.label(),
                    WeatherModeSetting::LiveSync.label(),
                ],
                selected: view.weather_mode.index(),
                bg: SurfaceRole::Card,
                x: 344,
                y: 514,
                w: 196,
                h: 26,
                id: ID_WEATHER_MODE,
            },
        );

        b.label(
            ID_LBL_WEATHER_MANUAL,
            "手动天气",
            br(28, 560, 56, 18),
            false,
        );
        let weather_idx = WEATHER_KINDS
            .iter()
            .position(|k| *k == view.weather_manual)
            .unwrap_or(0);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["晴", "晴光", "细雨", "飘雪", "落叶"],
                selected: weather_idx,
                bg: SurfaceRole::Card,
                x: 88,
                y: 556,
                w: 230,
                h: 26,
                id: ID_WEATHER_MANUAL,
            },
        );
        b.label(ID_LBL_WEATHER_CITY, "城市", br(326, 560, 32, 18), false);
        b.edit(
            ID_WEATHER_CITY,
            &view.weather_city,
            R_WEATHER_CITY,
            ES_AUTOHSCROLL as u32,
            "城市名，如 上海 / Beijing",
        );

        b.label(ID_LBL_VOLUME, "主音量", br(28, 602, 56, 18), false);
        b.edit(
            ID_VOLUME,
            &view.volume.to_string(),
            R_VOLUME,
            ES_NUMBER as u32,
            "80",
        );
        b.toggle(ID_MUTED, "静音", br(144, 598, 72, 26), view.muted);
        b.label(ID_LBL_AMBIENT_SOUND, "白噪音", br(224, 602, 46, 18), false);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["关", "呼噜", "细雨", "晴风", "随天气"],
                selected: index_of_str(&AMBIENT_SOUNDS, &view.ambient_sound),
                bg: SurfaceRole::Card,
                x: 274,
                y: 598,
                w: 266,
                h: 26,
                id: ID_AMBIENT_SOUND,
            },
        );

        b.label(ID_LBL_AMBIENT_VOL, "白噪音音量", br(28, 644, 72, 18), false);
        b.edit(
            ID_AMBIENT_VOL,
            &view.ambient_volume.to_string(),
            R_AMBIENT_VOL,
            ES_NUMBER as u32,
            "60",
        );
        b.toggle(
            ID_AMBIENT_FOLLOW_POMO,
            "专注期自动伴随白噪音",
            br(166, 640, 210, 26),
            view.ambient_follow_pomodoro,
        );

        // 3. 对话、Mod 与高级（右栏全高卡片）
        b.label(ID_SEC_LLM, "对话、Mod 与高级", br(574, 8, 180, 18), true);
        b.toggle(
            ID_LLM_ENABLED,
            "启用大模型",
            br(580, 36, 114, 26),
            view.llm_enabled,
        );
        b.label(ID_LBL_PROVIDER, "服务商", br(698, 40, 42, 18), false);
        let prov_idx = super::super::provider_index(&view.llm_provider);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["DeepSeek", "GLM", "自定义"],
                selected: prov_idx,
                bg: SurfaceRole::Card,
                x: 742,
                y: 36,
                w: 170,
                h: 26,
                id: ID_LLM_PROVIDER,
            },
        );
        b.label(ID_LBL_MODEL, "模型", br(580, 74, 42, 18), false);
        b.edit(
            ID_LLM_MODEL,
            &view.llm_model,
            R_MODEL,
            ES_AUTOHSCROLL as u32,
            super::super::handlers::model_cue_for_provider(prov_idx),
        );
        let pick_btn = b.button(
            ID_LLM_MODEL_PICK,
            "▾",
            R_MODEL_PICK,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = EnableWindow(pick_btn, false);
        let _ = b.button(
            ID_LLM_MODEL_FETCH,
            "获取",
            br(854, 70, 58, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        b.label_with(
            ID_LLM_MODEL_HINT,
            "",
            br(626, 98, 286, 16),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.label(ID_LBL_BASE_URL, "接口地址", br(580, 122, 54, 18), false);
        b.edit(
            ID_LLM_BASE_URL,
            &view.llm_base_url,
            R_BASE_URL,
            ES_AUTOHSCROLL as u32,
            super::super::handlers::url_cue_for_provider(prov_idx),
        );
        let (key_label, key_cue) = if view.llm_has_key {
            ("新密钥", "留空保留原密钥")
        } else {
            ("API 密钥", "粘贴 API 密钥")
        };
        b.label(ID_LBL_KEY, key_label, br(580, 156, 54, 18), false);
        b.edit(
            ID_LLM_KEY,
            "",
            R_KEY,
            (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            key_cue,
        );

        super::super::handlers::populate_mods_card(&b);
        super::super::handlers::populate_token_usage_card(&b);

        b.label(ID_LBL_DATA_DIR, "数据目录", br(580, 566, 56, 18), false);
        b.edit(
            ID_DATA_DIR,
            &view.data_dir,
            R_DATA_DIR,
            ES_AUTOHSCROLL as u32 | ES_READONLY_VAL,
            "",
        );
        let _ = b.button(
            ID_DATA_DIR_OPEN,
            "打开",
            br(790, 562, 58, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let change_btn = b.button(
            ID_DATA_DIR_CHANGE,
            "更改…",
            br(852, 562, 60, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = EnableWindow(
            change_btn,
            !view.data_dir_overridden && view.data_dir_writable,
        );
        let hint = initial_data_dir_hint(view);
        b.label_with(
            ID_DATA_DIR_HINT,
            &hint,
            br(580, 592, 332, 28),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.toggle(
            ID_SHOW_DEBUG_MENU,
            "在右键主菜单显示「调试面板…」",
            br(580, 634, 332, 26),
            view.show_debug_menu,
        );

        // 底部操作栏
        for (id, label, x, kind) in [
            (ID_CANCEL, "取消", 756, ButtonKind::Secondary),
            (ID_SAVE, "保存", 844, ButtonKind::Primary),
        ] {
            let _ = b.button(id, label, br(x, 700, 80, 28), kind, SurfaceRole::Window);
        }
    }
}
