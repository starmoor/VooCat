//! 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。

use whisker_core::{behavior::WanderFrequency, gaze::GazeMode};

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

/// 设置面板扩展会话数据（猫名读写、按实例改名与删除实例请求），由运行时在打开前注入、关闭后取回，
/// 保持 `SettingsView` / `SettingsPatch` 既有字段签名向后兼容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsExtras {
    pub cat_name: String,
    pub new_cat_name: Option<String>,
    pub delete_instance_ids: Vec<String>,
    /// 打开面板前由运行时注入的各实例当前猫名 `(instance_id, cat_name)`。
    pub instance_names: Vec<(String, String)>,
    /// 面板内在「实例管理」点「改名」后登记的 `(instance_id, new_cat_name)`。
    pub renamed_instances: Vec<(String, String)>,
}

static SESSION_EXTRAS: std::sync::Mutex<SettingsExtras> = std::sync::Mutex::new(SettingsExtras {
    cat_name: String::new(),
    new_cat_name: None,
    delete_instance_ids: Vec::new(),
    instance_names: Vec::new(),
    renamed_instances: Vec::new(),
});

/// 打开设置面板前由运行时注入当前猫名并清空上一轮遗留扩展项。
pub fn begin_session(cat_name: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        *guard = SettingsExtras {
            cat_name,
            new_cat_name: None,
            delete_instance_ids: Vec::new(),
            instance_names: Vec::new(),
            renamed_instances: Vec::new(),
        };
    }
}

/// 打开设置面板前由运行时注入全部已知实例的当前猫名列表。
pub fn set_instance_names(names: Vec<(String, String)>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.instance_names = names;
    }
}

/// 供平台设置面板读取指定实例的当前猫名。
pub fn instance_cat_name(id: &str) -> Option<String> {
    SESSION_EXTRAS.lock().ok().and_then(|g| {
        g.instance_names
            .iter()
            .find(|(inst_id, _)| inst_id == id)
            .map(|(_, name)| name.clone())
    })
}

/// 供平台设置面板在「实例管理」改名后同步更新缓存并登记待运行时热更新的改名记录。
pub fn set_instance_cat_name(id: String, name: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        if let Some((_, existing)) = guard.instance_names.iter_mut().find(|(k, _)| *k == id) {
            *existing = name.clone();
        } else {
            guard.instance_names.push((id.clone(), name.clone()));
        }
        if let Some((_, existing)) = guard.renamed_instances.iter_mut().find(|(k, _)| *k == id) {
            *existing = name;
        } else {
            guard.renamed_instances.push((id, name));
        }
    }
}

/// 格式化「实例管理」列表项：`猫名 (实例ID) [当前/运行中/未运行]`，无猫名时回退 `实例ID [状态]`。
pub fn format_instance_row(
    id: &str,
    cat_name: Option<&str>,
    running: bool,
    is_self: bool,
) -> String {
    let state = if is_self {
        "当前"
    } else if running {
        "运行中"
    } else {
        "未运行"
    };
    match cat_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => format!("{name} ({id}) [{state}]"),
        None => format!("{id} [{state}]"),
    }
}

/// 供平台设置面板读取当前猫名以初始化输入框。
pub fn current_cat_name() -> String {
    SESSION_EXTRAS
        .lock()
        .map(|g| g.cat_name.clone())
        .unwrap_or_default()
}

/// 供平台设置面板在点“保存”时写回用户修改后的猫名。
pub fn set_new_cat_name(name: Option<String>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.new_cat_name = name;
    }
}

/// 供平台设置面板在用户二次确认删除实例后登记待运行时处理的实例 ID（如当前实例或运行中实例）。
pub fn push_delete_instance(id: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock()
        && !guard.delete_instance_ids.contains(&id)
    {
        guard.delete_instance_ids.push(id);
    }
}

/// 设置面板关闭后由运行时取走并重置本轮扩展会话数据。
pub fn take_session() -> SettingsExtras {
    SESSION_EXTRAS
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_extras_session_roundtrip() {
        begin_session("小胖".into());
        set_instance_names(vec![("cat-1".into(), "小胖".into())]);
        assert_eq!(current_cat_name(), "小胖");
        assert_eq!(instance_cat_name("cat-1").as_deref(), Some("小胖"));
        set_instance_cat_name("cat-1".into(), "团子".into());
        set_instance_cat_name("cat-2".into(), "橘子".into());
        set_new_cat_name(Some("团子".into()));
        push_delete_instance("cat-2".into());
        push_delete_instance("cat-2".into());
        let taken = take_session();
        assert_eq!(taken.cat_name, "小胖");
        assert_eq!(taken.new_cat_name.as_deref(), Some("团子"));
        assert_eq!(taken.delete_instance_ids, vec!["cat-2".to_string()]);
        assert_eq!(
            taken.renamed_instances,
            vec![
                ("cat-1".to_string(), "团子".to_string()),
                ("cat-2".to_string(), "橘子".to_string()),
            ]
        );
        assert_eq!(take_session(), SettingsExtras::default());
    }

    #[test]
    fn format_instance_row_covers_named_fallback_and_states() {
        assert_eq!(
            format_instance_row("cat-1", Some("团子"), true, true),
            "团子 (cat-1) [当前]"
        );
        assert_eq!(
            format_instance_row("cat-2", Some("橘子"), true, false),
            "橘子 (cat-2) [运行中]"
        );
        assert_eq!(
            format_instance_row("cat-3", Some("  "), false, false),
            "cat-3 [未运行]"
        );
        assert_eq!(
            format_instance_row("cat-4", None, false, false),
            "cat-4 [未运行]"
        );
    }

    #[test]
    fn reminder_kind_parse_and_format_all_modes() {
        let interval = NewReminder {
            text: "喝口水".into(),
            every_minutes: 30,
            from: None,
            to: None,
        };
        assert_eq!(
            format_reminder_row(&interval.text, &parse_new_reminder_kind(&interval)),
            "[每30分] 喝口水"
        );
        let interval_win = NewReminder {
            text: "站起来".into(),
            every_minutes: 1,
            from: Some("09:00".into()),
            to: Some("18:00".into()),
        };
        assert_eq!(
            format_reminder_row(&interval_win.text, &parse_new_reminder_kind(&interval_win)),
            "[每1分 09:00-18:00] 站起来"
        );
        let daily = new_daily_reminder("晨会".into(), "09:30".into());
        assert_eq!(
            format_reminder_row(&daily.text, &parse_new_reminder_kind(&daily)),
            "[每天 09:30] 晨会"
        );
        let once = new_once_reminder("开会".into(), "14:00".into(), 1_700_000_000_000);
        assert_eq!(
            parse_new_reminder_kind(&once),
            ReminderKind::Once {
                label: "14:00".into(),
                at_unix_ms: 1_700_000_000_000,
                done: false,
            }
        );
        assert_eq!(
            format_reminder_row(&once.text, &parse_new_reminder_kind(&once)),
            "[单次 14:00] 开会"
        );
        assert_eq!(
            format_reminder_view_row(&ReminderView {
                id: "1".into(),
                text: "晨会".into(),
                every_minutes: 1440,
                window: Some("daily:09:30".into()),
            }),
            "[每天 09:30] 晨会"
        );
        assert_eq!(
            format_reminder_view_row(&ReminderView {
                id: "2".into(),
                text: "开会".into(),
                every_minutes: 1,
                window: Some("once-done:14:00".into()),
            }),
            "[单次 14:00 已完成] 开会"
        );
    }
}
