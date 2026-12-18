//! 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。
//!
//! 子模块导航：Mod 列表契约 `mods`、Token 用量契约 `token_usage`、会话扩展数据与回调 `session`、单元测试 `tests`。

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};

mod mods;
mod session;
mod token_usage;
pub use mods::{ModAction, ModActionOutcome, ModEntryView, ModHandler, format_mod_row};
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

/// 提醒调度语义分类（用于跨平台设置面板展示与解析）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderKind {
    Interval {
        every_minutes: u64,
        window: Option<String>,
    },
    Daily {
        at: String,
    },
    Once {
        label: String,
        at_unix_ms: u64,
        done: bool,
    },
}

/// 设置面板里展示的一条手动提醒。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderView {
    pub id: String,
    pub text: String,
    pub every_minutes: u64,
    pub window: Option<String>,
}

/// 构造「每天定点」新增提醒草稿（复用 `NewReminder` 既有字段，保持向后兼容）。
pub fn new_daily_reminder(text: String, at_hhmm: String) -> NewReminder {
    NewReminder {
        text,
        every_minutes: 1440,
        from: Some(format!("daily:{at_hhmm}")),
        to: Some("daily".to_string()),
    }
}

/// 构造「单次定点」新增提醒草稿。
pub fn new_once_reminder(text: String, label: String, at_unix_ms: u64) -> NewReminder {
    NewReminder {
        text,
        every_minutes: 1,
        from: Some(format!("once:{label}")),
        to: Some(format!("once:{at_unix_ms}")),
    }
}

/// 解析 `NewReminder` 对应的调度类型。
pub fn parse_new_reminder_kind(rem: &NewReminder) -> ReminderKind {
    if let (Some(f), Some(t)) = (rem.from.as_deref(), rem.to.as_deref()) {
        if let Some(at) = f.strip_prefix("daily:")
            && t == "daily"
        {
            return ReminderKind::Daily { at: at.to_string() };
        }
        if let Some(label) = f.strip_prefix("once:")
            && let Some(ms_raw) = t.strip_prefix("once:")
            && let Ok(at_unix_ms) = ms_raw.parse::<u64>()
        {
            return ReminderKind::Once {
                label: label.to_string(),
                at_unix_ms,
                done: false,
            };
        }
        return ReminderKind::Interval {
            every_minutes: rem.every_minutes,
            window: Some(format!("{f}-{t}")),
        };
    }
    ReminderKind::Interval {
        every_minutes: rem.every_minutes,
        window: None,
    }
}

/// 格式化提醒列表行：`[每30分] 喝口水`、`[每天 09:30] 晨会`、`[单次 14:00] 开会`。
pub fn format_reminder_row(text: &str, kind: &ReminderKind) -> String {
    match kind {
        ReminderKind::Interval {
            every_minutes,
            window: Some(win),
        } => format!("[每{every_minutes}分 {win}] {text}"),
        ReminderKind::Interval {
            every_minutes,
            window: None,
        } => format!("[每{every_minutes}分] {text}"),
        ReminderKind::Daily { at } => format!("[每天 {at}] {text}"),
        ReminderKind::Once { label, done, .. } => {
            if *done {
                format!("[单次 {label} 已完成] {text}")
            } else {
                format!("[单次 {label}] {text}")
            }
        }
    }
}

/// 格式化设置面板既有提醒条目。
pub fn format_reminder_view_row(rem: &ReminderView) -> String {
    let kind = match rem.window.as_deref() {
        Some(w) if w.starts_with("daily:") => ReminderKind::Daily {
            at: w.trim_start_matches("daily:").to_string(),
        },
        Some(w) if w.starts_with("once-done:") => ReminderKind::Once {
            label: w.trim_start_matches("once-done:").to_string(),
            at_unix_ms: 0,
            done: true,
        },
        Some(w) if w.starts_with("once:") => ReminderKind::Once {
            label: w.trim_start_matches("once:").to_string(),
            at_unix_ms: 0,
            done: false,
        },
        Some(w) => ReminderKind::Interval {
            every_minutes: rem.every_minutes,
            window: Some(w.to_string()),
        },
        None => ReminderKind::Interval {
            every_minutes: rem.every_minutes,
            window: None,
        },
    };
    format_reminder_row(&rem.text, &kind)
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

/// 面板里请求新增的一条提醒。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReminder {
    pub text: String,
    pub every_minutes: u64,
    pub from: Option<String>,
    pub to: Option<String>,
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
    /// `Some` 时更新程序旁 `data-dir.txt` 指针文件（下次重启生效，不搬移运行中目录）。
    pub data_dir: Option<String>,
    pub add_reminders: Vec<NewReminder>,
    pub remove_reminder_ids: Vec<String>,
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
            .field("data_dir", &self.data_dir)
            .field("add_reminders", &self.add_reminders)
            .field("remove_reminder_ids", &self.remove_reminder_ids)
            .field("start_new_instance", &self.start_new_instance)
            .field("stop_instance_ids", &self.stop_instance_ids)
            .finish()
    }
}

#[cfg(test)]
mod tests;
