//! 设置面板 5 分页单列分组卡片控件填充、外观/天气/白噪音选项映射与数据目录初始提示文案生成。

use whisker_core::event::WeatherKind;
use whisker_platform::settings::WeatherModeSetting;
use whisker_render::{
    AccessoryKind, AccessorySet,
    ui::{ColorMode, ThemeStyle, UiThemeSpec, controls::ButtonKind},
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

use crate::ui::SurfaceRole;

use super::super::sidebar::PAGE_TITLES;
use super::super::*;
use super::{
    Builder, ES_READONLY_VAL, FontHandles, R_BASE_URL, R_BEDTIME, R_DATA_DIR, R_KEY, R_MODEL,
    R_MODEL_PICK, R_POMO_BREAK, R_POMO_FOCUS, R_WEATHER_CITY, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL,
    br, sync_page_visibility,
};

pub(in crate::settings_dialog) const BUBBLE_SKINS: [&str; 3] =
    ["default", "warm-note", "starlight"];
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
    pane: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &SettingsView,
) {
    let b = Builder {
        host: hwnd,
        pane,
        inst,
        dpi,
        fonts,
    };
    unsafe {
        // 顶部当前分类大标题（位于主窗口固定顶栏）
        b.host_label(ID_PAGE_TITLE, PAGE_TITLES[0], br(196, 14, 320, 24), true);

        // Page 0: 陪伴与行为
        b.label(ID_LBL_WANDER, "自主散步", br(212, 56, 120, 18), false);
        let wander_idx = match view.wander {
            WanderFrequency::Off => 0,
            WanderFrequency::Rare => 1,
            WanderFrequency::Normal => 2,
        };
        let _ = b.segmented(
            ID_WANDER,
            br(540, 52, 204, 26),
            &["关闭", "偶尔", "正常"],
            wander_idx,
        );
        b.toggle(
            ID_DND,
            "免打扰（固定在屏幕空白区）",
            br(212, 90, 532, 26),
            view.do_not_disturb,
        );
        b.toggle(
            ID_AUTOSTART,
            "开机自动启动 VooCat",
            br(212, 128, 532, 26),
            view.autostart,
        );
        super::super::instances::populate_instances_card(&b, view);

        // Page 1: 外观与天气（卡片1 明暗/主题/气泡/画质 / 卡片2 多槽位配饰混搭 / 卡片3 微天气）
        let cur_spec = UiThemeSpec::parse(&view.ui_theme).unwrap_or_else(theme::spec);
        let mode_idx = ColorMode::ALL
            .iter()
            .position(|&m| m == cur_spec.mode)
            .unwrap_or(0);
        let style_idx = ThemeStyle::ALL
            .iter()
            .position(|&s| s == cur_spec.style)
            .unwrap_or(0);
        b.label(
            ID_LBL_UI_COLOR_MODE,
            "外观明暗",
            br(212, 58, 100, 18),
            false,
        );
        let _ = b.segmented(
            ID_UI_COLOR_MODE,
            br(504, 53, 240, 26),
            &[
                ColorMode::ALL[0].label(),
                ColorMode::ALL[1].label(),
                ColorMode::ALL[2].label(),
            ],
            mode_idx,
        );
        b.label(ID_LBL_UI_THEME, "主题风格", br(212, 100, 100, 18), false);
        let _ = b.segmented(
            ID_UI_THEME,
            br(474, 95, 270, 26),
            &[
                ThemeStyle::ALL[0].label(),
                ThemeStyle::ALL[1].label(),
                ThemeStyle::ALL[2].label(),
            ],
            style_idx,
        );
        b.label(ID_LBL_BUBBLE_SKIN, "气泡皮肤", br(212, 142, 120, 18), false);
        let _ = b.combo(
            ID_BUBBLE_SKIN,
            br(574, 137, 170, 26),
            &["云朵默认", "暖杏便签", "星光柔和"],
            index_of_str(&BUBBLE_SKINS, &view.bubble_skin),
        );
        b.toggle(
            ID_MOONLIGHT_TINT,
            "深夜月光柔化",
            br(212, 178, 532, 26),
            view.moonlight_tint,
        );
        b.label(
            ID_LBL_SHADOW_STYLE,
            "窗后阴影",
            br(212, 224, 120, 18),
            false,
        );
        let shadow_idx = usize::from(
            view.shadow_style == whisker_platform::settings::ShadowStyleSetting::NeutralHalo,
        );
        let _ = b.segmented(
            ID_SHADOW_STYLE,
            br(554, 219, 190, 26),
            &["经典暗影", "高对比描边"],
            shadow_idx,
        );
        b.label(ID_LBL_PET_SCALE, "小猫大小", br(212, 266, 120, 18), false);
        let _ = b.slider(
            ID_PET_SCALE,
            br(524, 261, 220, 26),
            i32::from(whisker_platform::settings::PET_SCALE_PCT_MIN),
            i32::from(whisker_platform::settings::PET_SCALE_PCT_MAX),
            5,
            i32::from(whisker_platform::settings::sanitize_pet_scale_pct(
                view.pet_scale_pct,
            )),
            Some(i32::from(whisker_platform::settings::PET_SCALE_PCT_DEFAULT)),
            "%",
        );

        let acc_set = AccessorySet::parse_csv(&view.accessory).unwrap_or(AccessorySet::EMPTY);
        let neck_idx = match acc_set.neck() {
            AccessoryKind::Bowtie => 1,
            AccessoryKind::Scarf => 2,
            _ => 0,
        };
        b.label(ID_LBL_ACCESSORY, "颈部配饰", br(212, 319, 120, 18), false);
        let _ = b.segmented(
            ID_ACCESSORY,
            br(504, 315, 240, 26),
            &["无", "酒红领结", "暖冬围巾"],
            neck_idx,
        );
        b.toggle(
            ID_ACC_STRAW_HAT,
            "头顶 · 夏日草帽",
            br(212, 354, 532, 26),
            acc_set.contains(AccessoryKind::StrawHat),
        );
        b.toggle(
            ID_ACC_STAR_CLIP,
            "耳侧 · 星光发夹",
            br(212, 392, 532, 26),
            acc_set.contains(AccessoryKind::StarClip),
        );
        b.toggle(
            ID_ACC_GLASSES,
            "面部 · 圆框眼镜",
            br(212, 431, 532, 26),
            acc_set.contains(AccessoryKind::Glasses),
        );

        b.label(
            ID_LBL_WEATHER_MODE,
            "微天气模式",
            br(212, 488, 120, 18),
            false,
        );
        let _ = b.segmented(
            ID_WEATHER_MODE,
            br(528, 484, 216, 26),
            &[
                WeatherModeSetting::Off.label(),
                WeatherModeSetting::Manual.label(),
                WeatherModeSetting::LiveSync.label(),
            ],
            view.weather_mode.index(),
        );
        b.label(
            ID_LBL_WEATHER_MANUAL,
            "手动天气",
            br(212, 530, 120, 18),
            false,
        );
        let weather_idx = WEATHER_KINDS
            .iter()
            .position(|k| *k == view.weather_manual)
            .unwrap_or(0);
        let _ = b.combo(
            ID_WEATHER_MANUAL,
            br(574, 525, 170, 26),
            &["晴", "晴光", "细雨", "飘雪", "落叶"],
            weather_idx,
        );
        b.label(
            ID_LBL_WEATHER_CITY,
            "实时同步城市",
            br(212, 572, 120, 18),
            false,
        );
        b.edit(
            ID_WEATHER_CITY,
            &view.weather_city,
            R_WEATHER_CITY,
            ES_AUTOHSCROLL as u32,
            "城市名，如 上海 / Beijing",
        );

        // Page 2: 声音与白噪音
        b.label(ID_LBL_VOLUME, "主音量", br(212, 58, 160, 18), false);
        let _ = b.slider(
            ID_VOLUME,
            br(524, 54, 220, 26),
            0,
            100,
            1,
            i32::from(view.volume.min(100)),
            None,
            "%",
        );
        b.toggle(
            ID_MUTED,
            "静音所有互动音效",
            br(212, 96, 532, 26),
            view.muted,
        );
        b.label(
            ID_LBL_AMBIENT_SOUND,
            "白噪音类型",
            br(212, 158, 120, 18),
            false,
        );
        let _ = b.combo(
            ID_AMBIENT_SOUND,
            br(574, 153, 170, 26),
            &["关", "呼噜", "细雨", "晴风", "随天气"],
            index_of_str(&AMBIENT_SOUNDS, &view.ambient_sound),
        );
        b.label(
            ID_LBL_AMBIENT_VOL,
            "白噪音音量",
            br(212, 200, 160, 18),
            false,
        );
        let _ = b.slider(
            ID_AMBIENT_VOL,
            br(524, 196, 220, 26),
            10,
            100,
            1,
            i32::from(view.ambient_volume.clamp(10, 100)),
            None,
            "%",
        );
        b.toggle(
            ID_AMBIENT_FOLLOW_POMO,
            "番茄钟专注期自动开启伴随白噪音",
            br(212, 238, 532, 26),
            view.ambient_follow_pomodoro,
        );

        // Page 3: 对话与 Mod
        b.toggle(
            ID_LLM_ENABLED,
            "启用大模型对话",
            br(212, 52, 532, 26),
            view.llm_enabled,
        );
        b.label(ID_LBL_PROVIDER, "服务商", br(212, 94, 80, 18), false);
        let prov_idx = super::super::provider_index(&view.llm_provider);
        let _ = b.segmented(
            ID_LLM_PROVIDER,
            br(504, 90, 240, 26),
            &["DeepSeek", "GLM", "自定义"],
            prov_idx,
        );
        b.label(ID_LBL_MODEL, "模型", br(212, 132, 68, 18), false);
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
            br(682, 128, 62, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        b.label_with(
            ID_LLM_MODEL_HINT,
            "",
            br(292, 155, 452, 15),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.label(ID_LBL_BASE_URL, "接口地址", br(212, 182, 68, 18), false);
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
        b.label(ID_LBL_KEY, key_label, br(212, 220, 68, 18), false);
        b.edit(
            ID_LLM_KEY,
            "",
            R_KEY,
            (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            key_cue,
        );
        super::super::handlers::populate_mods_card(&b);
        super::super::handlers::populate_token_usage_card(&b);

        // Page 4: 高级与数据
        b.label(ID_LBL_DATA_DIR, "数据目录", br(212, 60, 68, 18), false);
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
            br(604, 56, 66, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let change_btn = b.button(
            ID_DATA_DIR_CHANGE,
            "更改…",
            br(676, 56, 68, 26),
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
            br(212, 92, 532, 36),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.toggle(
            ID_SHOW_DEBUG_MENU,
            "在右键主菜单显示「调试面板…」",
            br(212, 168, 532, 26),
            view.show_debug_menu,
        );
        super::super::handlers::populate_font_tuning_card(&b);

        // Page 5: 专注与提醒（番茄钟预设胶囊 + 晚安时间 + 自绘提醒卡片 + 星期多选胶囊）
        b.label(
            ID_SEC_FOCUS_POMO,
            "专注预设 · 番茄钟",
            br(212, 54, 200, 18),
            true,
        );
        b.label(
            ID_LBL_POMO_FOCUS,
            "番茄钟 · 专注",
            br(212, 118, 88, 18),
            false,
        );
        b.label_with(
            ID_POMO_HINT,
            "范围 1–180 分",
            br(304, 119, 96, 16),
            fonts.caption,
            SS_NOPREFIX_VAL,
        );
        b.edit(
            ID_POMO_FOCUS,
            &view.pomodoro_focus_mins.to_string(),
            R_POMO_FOCUS,
            ES_NUMBER as u32,
            "25",
        );
        b.label(ID_UNIT_POMO_FOCUS, "分钟", br(572, 118, 28, 18), false);
        b.label(ID_LBL_POMO_BREAK, "休息", br(612, 118, 32, 18), false);
        b.edit(
            ID_POMO_BREAK,
            &view.pomodoro_break_mins.to_string(),
            R_POMO_BREAK,
            ES_NUMBER as u32,
            "5",
        );
        b.label(ID_UNIT_POMO_BREAK, "分钟", br(700, 118, 28, 18), false);
        b.label(ID_LBL_BEDTIME, "晚安时间", br(212, 156, 88, 18), false);
        b.label_with(
            ID_BEDTIME_HINT,
            "HH:MM（留空关闭）",
            br(304, 157, 320, 16),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        let bedtime_val = whisker_platform::settings::current_bedtime_hhmm().unwrap_or_default();
        b.edit(
            ID_BEDTIME,
            &bedtime_val,
            R_BEDTIME,
            ES_AUTOHSCROLL as u32,
            "23:30",
        );
        super::super::reminders::populate_reminders_card(&b, view);

        // Page 6: 软件更新
        super::super::handlers::populate_update_card(&b);

        // 固定底栏操作按钮（位于主窗口固定底栏）
        for (id, label, x, kind) in [
            (ID_CANCEL, "关闭", 584, ButtonKind::Secondary),
            (ID_SAVE, "保存", 678, ButtonKind::Primary),
        ] {
            let _ = b.host_button(id, label, br(x, 600, 82, 28), kind, SurfaceRole::Window);
        }

        // 初始仅显示第 0 页「陪伴与行为」
        sync_page_visibility(hwnd, 0, 0);
    }
}
