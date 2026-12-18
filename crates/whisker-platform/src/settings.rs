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

/// 规范化重复星期列表：仅保留 ISO `1..=7`（`1` = 周一、`7` = 周日），升序去重，为空返回 `None`。
pub fn normalize_weekdays_input(days: &[u8]) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = days
        .iter()
        .copied()
        .filter(|d| (1..=7).contains(d))
        .collect();
    out.sort_unstable();
    out.dedup();
    (!out.is_empty()).then_some(out)
}

/// 解析星期表达式：
/// - `weekdays` / `workdays` / `工作日` → `[1, 2, 3, 4, 5]`
/// - `weekend` / `weekends` / `周末` → `[6, 7]`
/// - `daily` / `everyday` / `每天` → `[]`（表示每天）
/// - 逗号分隔数字 `1,3,5`、英文缩写 `mon,wed,fri` 及区间 `mon-fri` / `1-5`。
pub fn parse_weekdays_input(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err(
            "--weekdays 不能为空，可写 weekdays、weekend、daily、1,3,5 或 mon-fri".to_string(),
        );
    }
    match trimmed.as_str() {
        "weekdays" | "workdays" | "工作日" => return Ok(vec![1, 2, 3, 4, 5]),
        "weekend" | "weekends" | "周末" => return Ok(vec![6, 7]),
        "daily" | "everyday" | "每天" => return Ok(Vec::new()),
        _ => {}
    }
    let mut out = Vec::new();
    for part in trimmed.split([',', '，']) {
        let tok = part.trim();
        if tok.is_empty() {
            return Err(format!("--weekdays 包含空项：{raw}"));
        }
        if let Some((start_raw, end_raw)) = tok.split_once('-') {
            let Some(start) = parse_single_weekday(start_raw.trim()) else {
                return Err(format!("无法识别的星期区间：{tok}"));
            };
            let Some(end) = parse_single_weekday(end_raw.trim()) else {
                return Err(format!("无法识别的星期区间：{tok}"));
            };
            if start > end {
                return Err(format!("星期区间起点不能晚于终点：{tok}"));
            }
            out.extend(start..=end);
        } else {
            let Some(day) = parse_single_weekday(tok) else {
                return Err(format!(
                    "无法识别的星期：{tok}，支持 weekdays/weekend/daily、1-7 或 mon-sun"
                ));
            };
            out.push(day);
        }
    }
    Ok(normalize_weekdays_input(&out).unwrap_or_default())
}

fn parse_single_weekday(tok: &str) -> Option<u8> {
    match tok {
        "1" | "mon" | "monday" | "周一" | "一" => Some(1),
        "2" | "tue" | "tues" | "tuesday" | "周二" | "二" => Some(2),
        "3" | "wed" | "wednesday" | "周三" | "三" => Some(3),
        "4" | "thu" | "thur" | "thurs" | "thursday" | "周四" | "四" => Some(4),
        "5" | "fri" | "friday" | "周五" | "五" => Some(5),
        "6" | "sat" | "saturday" | "周六" | "六" => Some(6),
        "7" | "sun" | "sunday" | "周日" | "周天" | "日" | "天" => Some(7),
        _ => None,
    }
}

/// 将 ISO 星期列表格式化为中文标签：`1..=5` → `工作日`，`6,7` → `周末`，空或全周 → `每天`，其余 → `周一、三、五`。
pub fn format_weekdays_label(days: &[u8]) -> String {
    let Some(norm) = normalize_weekdays_input(days) else {
        return "每天".to_string();
    };
    match norm.as_slice() {
        [1, 2, 3, 4, 5] => "工作日".to_string(),
        [6, 7] => "周末".to_string(),
        [1, 2, 3, 4, 5, 6, 7] => "每天".to_string(),
        other => {
            const NAMES: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
            let joined = other
                .iter()
                .map(|&d| NAMES[(d - 1) as usize])
                .collect::<Vec<_>>()
                .join("、");
            format!("周{joined}")
        }
    }
}

/// 设置面板里展示的一条手动提醒。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderView {
    pub id: String,
    pub text: String,
    pub every_minutes: u64,
    pub window: Option<String>,
    pub enabled: bool,
    pub weekdays: Option<Vec<u8>>,
    pub done: bool,
}

/// 构造「每天定点」新增提醒草稿（复用 `NewReminder` 既有字段，保持向后兼容）。
pub fn new_daily_reminder(text: String, at_hhmm: String) -> NewReminder {
    NewReminder {
        text,
        every_minutes: 1440,
        from: Some(format!("daily:{at_hhmm}")),
        to: Some("daily".to_string()),
        weekdays: None,
    }
}

/// 构造「单次定点」新增提醒草稿。
pub fn new_once_reminder(text: String, label: String, at_unix_ms: u64) -> NewReminder {
    NewReminder {
        text,
        every_minutes: 1,
        from: Some(format!("once:{label}")),
        to: Some(format!("once:{at_unix_ms}")),
        weekdays: None,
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

fn format_reminder_row_with(
    text: &str,
    kind: &ReminderKind,
    weekdays: Option<&[u8]>,
    enabled: bool,
) -> String {
    let head = match kind {
        ReminderKind::Interval {
            every_minutes,
            window: Some(win),
        } => format!("[每{every_minutes}分 {win}]"),
        ReminderKind::Interval {
            every_minutes,
            window: None,
        } => format!("[每{every_minutes}分]"),
        ReminderKind::Daily { at } => {
            let day_label = weekdays
                .map(format_weekdays_label)
                .unwrap_or_else(|| "每天".to_string());
            format!("[{day_label} {at}]")
        }
        ReminderKind::Once { label, done, .. } => {
            if *done {
                format!("[单次 {label} 已完成]")
            } else {
                format!("[单次 {label}]")
            }
        }
    };
    if enabled {
        format!("{head} {text}")
    } else {
        format!("{head} {text}（已停用）")
    }
}

/// 格式化提醒列表行：`[每30分] 喝口水`、`[每天 09:30] 晨会`、`[单次 14:00] 开会`。
pub fn format_reminder_row(text: &str, kind: &ReminderKind) -> String {
    format_reminder_row_with(text, kind, None, true)
}

/// 格式化新增提醒草稿列表行（含可选 `weekdays` 重复日标签）。
pub fn format_reminder_new_row(rem: &NewReminder) -> String {
    format_reminder_row_with(
        &rem.text,
        &parse_new_reminder_kind(rem),
        rem.weekdays.as_deref(),
        true,
    )
}

/// 格式化设置面板既有提醒条目（含重复日、已完成与停用状态）。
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
            done: rem.done,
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
    format_reminder_row_with(&rem.text, &kind, rem.weekdays.as_deref(), rem.enabled)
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
    pub weekdays: Option<Vec<u8>>,
}

impl NewReminder {
    /// 附加并规范化重复星期列表（仅保留 ISO `1..=7`，升序去重，为空置 `None`）。
    pub fn with_weekdays(mut self, weekdays: Option<Vec<u8>>) -> Self {
        self.weekdays = weekdays.as_deref().and_then(normalize_weekdays_input);
        self
    }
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
