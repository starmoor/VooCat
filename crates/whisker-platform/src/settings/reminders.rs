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

/// 番茄钟预设分钟数对 `(focus, break)`。
pub const POMO_PRESETS: [(u16, u16); 3] = [(25, 5), (50, 10), (15, 3)];
/// 「自定义」预设索引。
pub const POMO_PRESET_CUSTOM: usize = 3;

/// 设置面板中的提醒编辑槽位（区分已持久化条目与本次新增待保存条目）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderSlot {
    Existing(ReminderView),
    Added(NewReminder),
}

/// 根据专注与休息分钟数匹配预设胶囊索引，不匹配时返回「自定义」。
pub fn match_pomo_preset(focus_mins: u16, break_mins: u16) -> usize {
    POMO_PRESETS
        .iter()
        .position(|&(f, b)| f == focus_mins && b == break_mins)
        .unwrap_or(POMO_PRESET_CUSTOM)
}

/// 根据预设胶囊索引返回 `(focus, break)` 分钟数；「自定义」返回 `None`。
pub fn preset_minutes(index: usize) -> Option<(u16, u16)> {
    POMO_PRESETS.get(index).copied()
}

/// 将 ISO 星期列表（`1..=7`）转为长度为 7 的多选胶囊布尔向量；`None` 或空表视为全选（每天）。
pub fn weekdays_to_flags(weekdays: Option<&[u8]>) -> Vec<bool> {
    let Some(days) = weekdays.filter(|d| !d.is_empty()) else {
        return vec![true; 7];
    };
    let mut flags = vec![false; 7];
    for &d in days {
        if (1..=7).contains(&d) {
            flags[(d - 1) as usize] = true;
        }
    }
    if flags.iter().all(|&v| !v) {
        vec![true; 7]
    } else {
        flags
    }
}

/// 将长度为 7 的多选胶囊布尔向量转为用于校验与保存的星期参数（全选或空均视作 `每天` / `None`）。
pub fn flags_to_weekdays(flags: &[bool]) -> Option<Vec<u8>> {
    let days: Vec<u8> = flags
        .iter()
        .take(7)
        .enumerate()
        .filter_map(|(i, &on)| on.then_some((i + 1) as u8))
        .collect();
    if days.is_empty() || days.len() == 7 {
        None
    } else {
        Some(days)
    }
}

/// 将布尔向量转为提醒校验所需的星期表达式（如 `"1,3,5"` 或 `"每天"`）。
pub fn flags_to_days_expr(flags: &[bool]) -> String {
    match flags_to_weekdays(flags) {
        None => "每天".to_string(),
        Some(days) => days.iter().map(u8::to_string).collect::<Vec<_>>().join(","),
    }
}

/// 生成提醒卡片的副标题规则摘要（如 `每天 10:30` / `周一、三、五 18:00` / `每 45 分钟`）。
pub fn reminder_rule_summary(slot: &ReminderSlot) -> String {
    match slot {
        ReminderSlot::Existing(view) => view_rule_summary(view),
        ReminderSlot::Added(rem) => match parse_new_reminder_kind(rem) {
            ReminderKind::Interval {
                every_minutes,
                window: Some(win),
            } => format!("每 {every_minutes} 分钟 · {win} · 待保存"),
            ReminderKind::Interval {
                every_minutes,
                window: None,
            } => format!("每 {every_minutes} 分钟 · 待保存"),
            ReminderKind::Daily { at } => {
                let days = rem
                    .weekdays
                    .as_deref()
                    .map(format_weekdays_label)
                    .unwrap_or_else(|| "每天".to_string());
                format!("{days} {at} · 待保存")
            }
            ReminderKind::Once { label, .. } => format!("单次 {label} · 待保存"),
        },
    }
}

/// 生成已有提醒条目的副标题规则摘要。
pub fn view_rule_summary(view: &ReminderView) -> String {
    let base = match view.window.as_deref() {
        Some(w) if w.starts_with("daily:") => {
            let at = w.trim_start_matches("daily:");
            let days = view
                .weekdays
                .as_deref()
                .map(format_weekdays_label)
                .unwrap_or_else(|| "每天".to_string());
            format!("{days} {at}")
        }
        Some(w) if w.starts_with("once-done:") => {
            format!("单次 {} · 已完成", w.trim_start_matches("once-done:"))
        }
        Some(w) if w.starts_with("once:") => {
            let lbl = w.trim_start_matches("once:");
            if view.done {
                format!("单次 {lbl} · 已完成")
            } else {
                format!("单次 {lbl}")
            }
        }
        Some(w) if !w.trim().is_empty() => format!("每 {} 分钟 · {w}", view.every_minutes),
        _ => format!("每 {} 分钟", view.every_minutes),
    };
    if !view.enabled && !view.done {
        format!("{base} · 已停用")
    } else {
        base
    }
}

/// 从已有或新增提醒槽位提取用于回填编辑器的字段：`(mode, text, every, window, at, weekday_flags)`。
pub fn extract_slot_editor(
    slot: &ReminderSlot,
) -> (usize, String, String, String, String, Vec<bool>) {
    match slot {
        ReminderSlot::Existing(view) => match view.window.as_deref() {
            Some(w) if w.starts_with("daily:") => (
                1,
                view.text.clone(),
                "45".to_string(),
                String::new(),
                w.trim_start_matches("daily:").to_string(),
                weekdays_to_flags(view.weekdays.as_deref()),
            ),
            Some(w) if w.starts_with("once:") || w.starts_with("once-done:") => {
                let lbl = w
                    .strip_prefix("once-done:")
                    .or_else(|| w.strip_prefix("once:"))
                    .unwrap_or(w);
                (
                    2,
                    view.text.clone(),
                    "45".to_string(),
                    String::new(),
                    lbl.to_string(),
                    vec![true; 7],
                )
            }
            Some(w) => (
                0,
                view.text.clone(),
                view.every_minutes.to_string(),
                w.to_string(),
                String::new(),
                vec![true; 7],
            ),
            None => (
                0,
                view.text.clone(),
                view.every_minutes.to_string(),
                String::new(),
                String::new(),
                vec![true; 7],
            ),
        },
        ReminderSlot::Added(rem) => match parse_new_reminder_kind(rem) {
            ReminderKind::Interval {
                every_minutes,
                window,
            } => (
                0,
                rem.text.clone(),
                every_minutes.to_string(),
                window.unwrap_or_default(),
                String::new(),
                vec![true; 7],
            ),
            ReminderKind::Daily { at } => (
                1,
                rem.text.clone(),
                "45".to_string(),
                String::new(),
                at,
                weekdays_to_flags(rem.weekdays.as_deref()),
            ),
            ReminderKind::Once { label, .. } => (
                2,
                rem.text.clone(),
                "45".to_string(),
                String::new(),
                label,
                vec![true; 7],
            ),
        },
    }
}

/// 校验晚安时间输入（`HH:MM`，支持中文冒号 `：`；留空表示关闭返回 `Ok(None)`）。
pub fn validate_bedtime_input(raw: &str) -> Result<Option<String>, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let normalized = trimmed.replace('：', ":");
    let Some((h_raw, m_raw)) = normalized.split_once(':') else {
        return Err("格式应为 HH:MM（如 23:30），留空关闭");
    };
    let (Ok(h), Ok(m)) = (h_raw.trim().parse::<u32>(), m_raw.trim().parse::<u32>()) else {
        return Err("格式应为 HH:MM（如 23:30），留空关闭");
    };
    if h >= 24 || m >= 60 {
        return Err("小时需在 0–23、分钟需在 0–59 之间");
    }
    Ok(Some(format!("{h:02}:{m:02}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pomo_preset_matching_and_mapping() {
        assert_eq!(match_pomo_preset(25, 5), 0);
        assert_eq!(match_pomo_preset(50, 10), 1);
        assert_eq!(match_pomo_preset(15, 3), 2);
        assert_eq!(match_pomo_preset(40, 8), POMO_PRESET_CUSTOM);
        assert_eq!(match_pomo_preset(25, 10), POMO_PRESET_CUSTOM);
        assert_eq!(preset_minutes(0), Some((25, 5)));
        assert_eq!(preset_minutes(1), Some((50, 10)));
        assert_eq!(preset_minutes(2), Some((15, 3)));
        assert_eq!(preset_minutes(POMO_PRESET_CUSTOM), None);
    }

    #[test]
    fn weekday_flags_roundtrip_conversion() {
        assert_eq!(weekdays_to_flags(None), vec![true; 7]);
        assert_eq!(weekdays_to_flags(Some(&[])), vec![true; 7]);
        assert_eq!(
            weekdays_to_flags(Some(&[1, 3, 5])),
            vec![true, false, true, false, true, false, false]
        );
        assert_eq!(flags_to_weekdays(&[true; 7]), None);
        assert_eq!(flags_to_weekdays(&[false; 7]), None);
        assert_eq!(
            flags_to_weekdays(&[true, false, true, false, true, false, false]),
            Some(vec![1, 3, 5])
        );
        assert_eq!(
            flags_to_days_expr(&[true, true, true, true, true, false, false]),
            "1,2,3,4,5"
        );
        assert_eq!(flags_to_days_expr(&[true; 7]), "每天");
    }

    #[test]
    fn reminder_summary_and_backfill_extraction() {
        let daily_view = ReminderView {
            id: "r1".to_string(),
            text: "站起来活动".to_string(),
            every_minutes: 1440,
            window: Some("daily:10:30".to_string()),
            enabled: true,
            weekdays: Some(vec![1, 3, 5]),
            done: false,
        };
        assert_eq!(view_rule_summary(&daily_view), "周一、三、五 10:30");
        let slot = ReminderSlot::Existing(daily_view);
        assert_eq!(reminder_rule_summary(&slot), "周一、三、五 10:30");

        let (mode, text, _, _, at, flags) = extract_slot_editor(&slot);
        assert_eq!(mode, 1);
        assert_eq!(text, "站起来活动");
        assert_eq!(at, "10:30");
        assert_eq!(flags, vec![true, false, true, false, true, false, false]);

        let interval_added = ReminderSlot::Added(NewReminder {
            text: "喝水".to_string(),
            every_minutes: 45,
            from: Some("09:00".to_string()),
            to: Some("18:00".to_string()),
            weekdays: None,
        });
        assert!(reminder_rule_summary(&interval_added).contains("每 45 分钟"));
        assert!(reminder_rule_summary(&interval_added).contains("待保存"));

        let daily_added = ReminderSlot::Added(
            new_daily_reminder("晚间复盘".to_string(), "18:00".to_string())
                .with_weekdays(Some(vec![1, 2, 3, 4, 5])),
        );
        assert_eq!(reminder_rule_summary(&daily_added), "工作日 18:00 · 待保存");
    }

    #[test]
    fn bedtime_input_validation() {
        assert_eq!(validate_bedtime_input(""), Ok(None));
        assert_eq!(validate_bedtime_input("   "), Ok(None));
        assert_eq!(
            validate_bedtime_input("23:30"),
            Ok(Some("23:30".to_string()))
        );
        assert_eq!(
            validate_bedtime_input("9：05"),
            Ok(Some("09:05".to_string()))
        );
        assert!(validate_bedtime_input("24:00").is_err());
        assert!(validate_bedtime_input("12:60").is_err());
        assert!(validate_bedtime_input("abc").is_err());
    }
}
