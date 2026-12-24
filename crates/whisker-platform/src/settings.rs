//! 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。
//!
//! 子模块导航：Mod 列表契约 `mods`、表单归一化 `normalize`、提醒契约与格式化 `reminders`、Token 用量契约 `token_usage`、软件更新契约 `updater`、会话扩展数据与回调 `session`、单元测试 `tests`。

use whisker_core::{behavior::WanderFrequency, event::WeatherKind, gaze::GazeMode};

mod mods;
mod normalize;
pub mod reminders;
mod session;
mod token_usage;
mod updater;
pub use mods::{ModAction, ModActionOutcome, ModEntryView, ModHandler, format_mod_row};
pub use normalize::{parse_pomodoro_minutes, provider_index, resolve_provider, same_data_dir};
pub use reminders::{
    NewReminder, POMO_PRESET_CUSTOM, POMO_PRESETS, ReminderKind, ReminderSlot, ReminderView,
    extract_slot_editor, flags_to_days_expr, flags_to_weekdays, format_reminder_new_row,
    format_reminder_row, format_reminder_view_row, format_weekdays_label, match_pomo_preset,
    new_daily_reminder, new_once_reminder, normalize_weekdays_input, parse_new_reminder_kind,
    parse_weekdays_input, preset_minutes, reminder_rule_summary, validate_bedtime_input,
    view_rule_summary, weekdays_to_flags,
};
pub use session::{
    LiveSettingsPatch, ModelListFetcher, ModelListRequest, SettingsExtras, begin_session,
    current_bedtime_hhmm, current_cat_name, current_session_token, format_instance_row,
    initial_mods, instance_cat_name, is_update_cancelled, mark_mods_reload_requested,
    mark_mods_reload_requested_for, mod_handler, model_fetcher, push_delete_instance,
    push_live_patch, report_update_progress, request_update_cancel, reset_update_cancel,
    set_bedtime_hhmm, set_initial_mods, set_instance_cat_name, set_instance_names, set_mod_handler,
    set_model_fetcher, set_new_bedtime_hhmm, set_new_cat_name, set_token_usage_loader,
    set_update_config, set_update_handler, set_update_progress_reporter, take_live_patch,
    take_session, token_usage_loader, update_config, update_handler,
};
pub use token_usage::{
    TokenUsageBucketView, TokenUsageCounts, TokenUsageLoader, TokenUsageView,
    format_token_usage_text,
};
pub use updater::{
    UpdateAction, UpdateActionOutcome, UpdateCheckOutcome, UpdateConfigView, UpdateHandler,
    UpdateProgressReporter, UpdateReleaseInfo,
};

/// 窗后阴影样式配置（对应 `whisker_render::scene::ShadowStyle`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShadowStyleSetting {
    /// 经典暗影（默认，与既有视觉快照逐像素一致）。
    #[default]
    Dark,
    /// 中性灰高对比描边，提高深色/纯黑窗口下猫影辨识度。
    NeutralHalo,
}

impl ShadowStyleSetting {
    /// 序列化与 CLI 使用的小写标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::NeutralHalo => "neutral_halo",
        }
    }

    /// 解析配置文件或命令行参数（忽略首尾空白与 ASCII 大小写）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "neutral_halo" => Some(Self::NeutralHalo),
            _ => None,
        }
    }

    /// 面向用户的中文展示标签。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "经典暗影",
            Self::NeutralHalo => "高对比描边",
        }
    }
}

/// 桌面微天气模式配置（支持关闭、手动指定与非阻塞实时同步）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WeatherModeSetting {
    /// 关闭桌面微天气（默认，零氛围粒子）。
    #[default]
    Off,
    /// 手动指定微天气类型。
    Manual,
    /// 跟随配置城市实时同步天气。
    LiveSync,
}

impl WeatherModeSetting {
    /// 序列化与配置使用的稳定小写标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Manual => "manual",
            Self::LiveSync => "live_sync",
        }
    }

    /// 解析配置值（忽略首尾空白与 ASCII 大小写）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "manual" => Some(Self::Manual),
            "live_sync" | "live" | "auto" => Some(Self::LiveSync),
            _ => None,
        }
    }

    /// 面向用户的中文短标签。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::Manual => "手动",
            Self::LiveSync => "实时同步",
        }
    }

    /// 映射到分段控件下标。
    pub const fn index(self) -> usize {
        match self {
            Self::Off => 0,
            Self::Manual => 1,
            Self::LiveSync => 2,
        }
    }

    /// 从分段控件下标还原模式。
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Manual,
            2 => Self::LiveSync,
            _ => Self::Off,
        }
    }
}

/// 将 `WeatherKind` 映射为配置持久化的稳定小写标识。
pub const fn weather_kind_as_str(kind: WeatherKind) -> &'static str {
    match kind {
        WeatherKind::Clear => "clear",
        WeatherKind::Sunbeam => "sunbeam",
        WeatherKind::Rain => "rain",
        WeatherKind::Snow => "snow",
        WeatherKind::Leaves => "leaves",
    }
}

/// 解析配置中的微天气类型标识。
pub fn parse_weather_kind(raw: &str) -> Option<WeatherKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "clear" => Some(WeatherKind::Clear),
        "sunbeam" => Some(WeatherKind::Sunbeam),
        "rain" => Some(WeatherKind::Rain),
        "snow" => Some(WeatherKind::Snow),
        "leaves" => Some(WeatherKind::Leaves),
        _ => None,
    }
}

/// 实时天气城市名允许的最大字符数。
pub const MAX_WEATHER_CITY_CHARS: usize = 80;

/// 规整实时天气城市名：去首尾空白并截断至最大字符数。
pub fn normalize_weather_city(raw: &str) -> String {
    raw.trim().chars().take(MAX_WEATHER_CITY_CHARS).collect()
}

/// 设置面板里展示的一只实例。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceView {
    pub id: String,
    pub running: bool,
    pub is_self: bool,
}

/// 打开设置面板时传入的当前状态快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsView {
    pub llm_enabled: bool,
    pub llm_provider: String,
    pub llm_model: String,
    pub llm_base_url: String,
    /// 已配置过密钥时为真，面板里不回显明文密钥。
    pub llm_has_key: bool,
    pub volume: u8,
    pub muted: bool,
    pub autostart: bool,
    pub wander: WanderFrequency,
    pub do_not_disturb: bool,
    pub gaze_mode: GazeMode,
    pub shadow_style: ShadowStyleSetting,
    /// 番茄钟专注时长（分钟，默认 25，范围 1..=180）。
    pub pomodoro_focus_mins: u16,
    /// 番茄钟休息时长（分钟，默认 5，范围 1..=180）。
    pub pomodoro_break_mins: u16,
    /// 小配饰标识：`none | bowtie | scarf | straw-hat | star-clip`。
    pub accessory: String,
    /// 气泡微边框皮肤：`default | warm-note | starlight`。
    pub bubble_skin: String,
    /// 深夜月光柔化开关。
    pub moonlight_tint: bool,
    /// 全局 UI 主题预设：`system | light | dark | warm-paper | midnight`。
    pub ui_theme: String,
    /// 小猫模型整体缩放百分比（默认 100，范围 60..=160）。
    pub pet_scale_pct: u16,
    /// 桌面微天气模式：`off | manual | live_sync`。
    pub weather_mode: WeatherModeSetting,
    /// 手动微天气类型。
    pub weather_manual: WeatherKind,
    /// 实时同步城市名（可为空，空时不发起网络请求）。
    pub weather_city: String,
    /// 伴随白噪音模式：`off | purr | rain | sunbeam | auto`。
    pub ambient_sound: String,
    /// 伴随白噪音音量（10..=100）。
    pub ambient_volume: u8,
    /// 番茄钟专注期自动开启伴随白噪音。
    pub ambient_follow_pomodoro: bool,
    /// 是否在右键主菜单显示「调试面板…」入口（默认 false）。
    pub show_debug_menu: bool,
    /// 当前运行生效的数据根目录路径（只读展示与「打开文件夹」目标）。
    pub data_dir: String,
    /// 是否因非空 `VOOCAT_HOME` 环境变量覆盖而禁用更改按钮。
    pub data_dir_overridden: bool,
    /// 程序目录是否可写（不可写时禁用更改按钮）。
    pub data_dir_writable: bool,
    /// 已写入指针文件但待下次重启生效的新数据目录（与当前不同时非空）。
    pub pending_data_dir: Option<String>,
    pub reminders: Vec<ReminderView>,
    pub instances: Vec<InstanceView>,
}

/// 用户在设置面板点击“保存”后交回运行时的变更集。
#[derive(Clone, PartialEq, Eq)]
pub struct SettingsPatch {
    pub llm_enabled: bool,
    pub llm_provider: String,
    pub llm_model: String,
    pub llm_base_url: String,
    /// `Some` 且非空时更新密钥；`None` 或空串时保留原有密钥。
    pub llm_api_key: Option<String>,
    pub volume: u8,
    pub muted: bool,
    pub autostart: bool,
    pub wander: WanderFrequency,
    pub do_not_disturb: bool,
    pub gaze_mode: GazeMode,
    pub shadow_style: ShadowStyleSetting,
    pub pomodoro_focus_mins: u16,
    pub pomodoro_break_mins: u16,
    pub accessory: String,
    pub bubble_skin: String,
    pub moonlight_tint: bool,
    pub ui_theme: String,
    pub pet_scale_pct: u16,
    pub weather_mode: WeatherModeSetting,
    pub weather_manual: WeatherKind,
    pub weather_city: String,
    pub ambient_sound: String,
    pub ambient_volume: u8,
    pub ambient_follow_pomodoro: bool,
    pub show_debug_menu: bool,
    /// `Some` 时更新程序旁 `data-dir.txt` 指针文件（下次重启生效，不搬移运行中目录）。
    pub data_dir: Option<String>,
    pub add_reminders: Vec<NewReminder>,
    pub remove_reminder_ids: Vec<String>,
    /// 幂等切换既有提醒的启停状态 `(id, enabled)`。
    pub set_reminder_enabled: Vec<(String, bool)>,
    /// 为 `true` 时保存时清理全部 `once:done` 已完成提醒。
    pub prune_done_reminders: bool,
    pub start_new_instance: bool,
    pub stop_instance_ids: Vec<String>,
}

impl std::fmt::Debug for SettingsPatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsPatch")
            .field("llm_enabled", &self.llm_enabled)
            .field("llm_provider", &self.llm_provider)
            .field("llm_model", &self.llm_model)
            .field("llm_base_url", &self.llm_base_url)
            .field(
                "llm_api_key",
                &self.llm_api_key.as_deref().map(|_| "<隐去>"),
            )
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .field("autostart", &self.autostart)
            .field("wander", &self.wander)
            .field("do_not_disturb", &self.do_not_disturb)
            .field("gaze_mode", &self.gaze_mode)
            .field("shadow_style", &self.shadow_style)
            .field("pomodoro_focus_mins", &self.pomodoro_focus_mins)
            .field("pomodoro_break_mins", &self.pomodoro_break_mins)
            .field("accessory", &self.accessory)
            .field("bubble_skin", &self.bubble_skin)
            .field("moonlight_tint", &self.moonlight_tint)
            .field("ui_theme", &self.ui_theme)
            .field("weather_mode", &self.weather_mode)
            .field("weather_manual", &self.weather_manual)
            .field("weather_city", &self.weather_city)
            .field("ambient_sound", &self.ambient_sound)
            .field("ambient_volume", &self.ambient_volume)
            .field("ambient_follow_pomodoro", &self.ambient_follow_pomodoro)
            .field("show_debug_menu", &self.show_debug_menu)
            .field("data_dir", &self.data_dir)
            .field("add_reminders", &self.add_reminders)
            .field("remove_reminder_ids", &self.remove_reminder_ids)
            .field("set_reminder_enabled", &self.set_reminder_enabled)
            .field("prune_done_reminders", &self.prune_done_reminders)
            .field("start_new_instance", &self.start_new_instance)
            .field("stop_instance_ids", &self.stop_instance_ids)
            .finish()
    }
}

impl Default for SettingsView {
    fn default() -> Self {
        Self {
            llm_enabled: false,
            llm_provider: "deepseek".to_string(),
            llm_model: String::new(),
            llm_base_url: String::new(),
            llm_has_key: false,
            volume: 80,
            muted: false,
            autostart: false,
            wander: WanderFrequency::Rare,
            do_not_disturb: false,
            gaze_mode: GazeMode::Action,
            shadow_style: ShadowStyleSetting::Dark,
            pomodoro_focus_mins: 25,
            pomodoro_break_mins: 5,
            accessory: "none".to_string(),
            bubble_skin: "default".to_string(),
            moonlight_tint: false,
            ui_theme: "system".to_string(),
            pet_scale_pct: PET_SCALE_PCT_DEFAULT,
            weather_mode: WeatherModeSetting::Off,
            weather_manual: WeatherKind::Clear,
            weather_city: String::new(),
            ambient_sound: "off".to_string(),
            ambient_volume: 60,
            ambient_follow_pomodoro: false,
            show_debug_menu: false,
            data_dir: String::new(),
            data_dir_overridden: false,
            data_dir_writable: false,
            pending_data_dir: None,
            reminders: Vec::new(),
            instances: Vec::new(),
        }
    }
}

impl Default for SettingsPatch {
    fn default() -> Self {
        Self {
            llm_enabled: false,
            llm_provider: "deepseek".to_string(),
            llm_model: String::new(),
            llm_base_url: String::new(),
            llm_api_key: None,
            volume: 80,
            muted: false,
            autostart: false,
            wander: WanderFrequency::Rare,
            do_not_disturb: false,
            gaze_mode: GazeMode::Action,
            shadow_style: ShadowStyleSetting::Dark,
            pomodoro_focus_mins: 25,
            pomodoro_break_mins: 5,
            accessory: "none".to_string(),
            bubble_skin: "default".to_string(),
            moonlight_tint: false,
            ui_theme: "system".to_string(),
            pet_scale_pct: PET_SCALE_PCT_DEFAULT,
            weather_mode: WeatherModeSetting::Off,
            weather_manual: WeatherKind::Clear,
            weather_city: String::new(),
            ambient_sound: "off".to_string(),
            ambient_volume: 60,
            ambient_follow_pomodoro: false,
            show_debug_menu: false,
            data_dir: None,
            add_reminders: Vec::new(),
            remove_reminder_ids: Vec::new(),
            set_reminder_enabled: Vec::new(),
            prune_done_reminders: false,
            start_new_instance: false,
            stop_instance_ids: Vec::new(),
        }
    }
}

/// 小猫整体缩放百分比默认与允许范围（60%..=160%，默认 100%）。
pub const PET_SCALE_PCT_DEFAULT: u16 = 100;
pub const PET_SCALE_PCT_MIN: u16 = 60;
pub const PET_SCALE_PCT_MAX: u16 = 160;
/// 设置面板四档离散预设：迷你 75% / 标准 100% / 偏大 125% / 超大 150%。
pub const PET_SCALE_PRESETS: [u16; 4] = [75, 100, 125, 150];

/// 钳制小猫整体缩放百分比；`0`（旧配置缺省或异常值）回落默认 `100`。
pub const fn sanitize_pet_scale_pct(pct: u16) -> u16 {
    if pct == 0 {
        PET_SCALE_PCT_DEFAULT
    } else if pct < PET_SCALE_PCT_MIN {
        PET_SCALE_PCT_MIN
    } else if pct > PET_SCALE_PCT_MAX {
        PET_SCALE_PCT_MAX
    } else {
        pct
    }
}

/// 将小猫缩放百分比换算为乘数（默认 `1.0`）。
pub fn pet_scale_factor(pct: u16) -> f32 {
    sanitize_pet_scale_pct(pct) as f32 / 100.0
}

/// 将任意缩放百分比吸附到最接近的 4 档设置面板分段下标。
pub fn pet_scale_preset_index(pct: u16) -> usize {
    let clamped = sanitize_pet_scale_pct(pct);
    let mut best_idx = 1usize;
    let mut best_diff = u16::MAX;
    for (i, &preset) in PET_SCALE_PRESETS.iter().enumerate() {
        let diff = clamped.abs_diff(preset);
        if diff < best_diff {
            best_diff = diff;
            best_idx = i;
        }
    }
    best_idx
}

/// 将设置面板分段下标映射回对应的小猫缩放百分比。
pub const fn pet_scale_pct_from_index(idx: usize) -> u16 {
    if idx < PET_SCALE_PRESETS.len() {
        PET_SCALE_PRESETS[idx]
    } else {
        PET_SCALE_PCT_DEFAULT
    }
}

#[cfg(test)]
mod tests;
