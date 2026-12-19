//! 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。
//!
//! 子模块导航：Mod 列表契约 `mods`、提醒契约与格式化 `reminders`、Token 用量契约 `token_usage`、会话扩展数据与回调 `session`、单元测试 `tests`。

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};

mod mods;
mod reminders;
mod session;
mod token_usage;
pub use mods::{ModAction, ModActionOutcome, ModEntryView, ModHandler, format_mod_row};
pub use reminders::{
    NewReminder, ReminderKind, ReminderView, format_reminder_new_row, format_reminder_row,
    format_reminder_view_row, format_weekdays_label, new_daily_reminder, new_once_reminder,
    normalize_weekdays_input, parse_new_reminder_kind, parse_weekdays_input,
};
pub use session::{
    ModelListFetcher, ModelListRequest, SettingsExtras, begin_session, current_cat_name,
    current_session_token, format_instance_row, initial_mods, instance_cat_name,
    mark_mods_reload_requested, mark_mods_reload_requested_for, mod_handler, model_fetcher,
    push_delete_instance, set_initial_mods, set_instance_cat_name, set_instance_names,
    set_mod_handler, set_model_fetcher, set_new_cat_name, set_token_usage_loader, take_session,
    token_usage_loader,
};
pub use token_usage::{
    TokenUsageBucketView, TokenUsageCounts, TokenUsageLoader, TokenUsageView,
    format_token_usage_text,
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

#[cfg(test)]
mod tests;
