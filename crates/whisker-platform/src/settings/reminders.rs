//! 设置面板中的提醒数据契约、星期表达式解析与列表行格式化辅助。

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
