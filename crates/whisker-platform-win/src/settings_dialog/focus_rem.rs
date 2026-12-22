//! 设置面板第 6 页「专注与提醒」的纯逻辑辅助：番茄钟预设胶囊、星期多选胶囊转换、提醒卡片摘要与晚安时间校验。

use whisker_platform::settings::{ReminderView, format_weekdays_label, parse_new_reminder_kind};
use whisker_render::ui::UiRect;

use crate::ui::{card_list::CardItem, card_list::CardListSpec, pill_group::PillGroupSpec};

use super::ReminderSlot;

/// 番茄钟预设胶囊标签（末项固定为「自定义」）。
pub(super) const POMO_PRESET_LABELS: [&str; 4] = ["25/5", "50/10", "15/3", "自定义"];
/// 番茄钟预设分钟数对 `(focus, break)`。
pub(super) const POMO_PRESETS: [(u16, u16); 3] = [(25, 5), (50, 10), (15, 3)];
/// 「自定义」预设索引。
pub(super) const POMO_PRESET_CUSTOM: usize = 3;
/// 星期多选胶囊标签（ISO 1..=7 对应索引 0..=6）。
pub(super) const WEEKDAY_LABELS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

/// 番茄钟预设胶囊组逻辑矩形（Page 5 Card 0）。
pub(super) const POMO_PILL_SPEC: PillGroupSpec = PillGroupSpec {
    rect: UiRect::new(212.0, 76.0, 320.0, 26.0),
    gap: 8.0,
    radius: 13.0,
};

/// 星期多选胶囊组逻辑矩形（Page 5 Card 1 每天模式）。
pub(super) const WEEKDAY_PILL_SPEC: PillGroupSpec = PillGroupSpec {
    rect: UiRect::new(298.0, 504.0, 342.0, 26.0),
    gap: 5.0,
    radius: 13.0,
};

/// 自绘提醒卡片列表逻辑矩形（Page 5 Card 1）。
pub(super) const REM_CARD_LIST_SPEC: CardListSpec = CardListSpec {
    rect: UiRect::new(212.0, 250.0, 532.0, 166.0),
    row_h: 50.0,
    gap: 6.0,
    radius: 10.0,
};

/// 根据专注与休息分钟数匹配预设胶囊索引，不匹配时返回「自定义」。
pub(super) fn match_pomo_preset(focus_mins: u16, break_mins: u16) -> usize {
    POMO_PRESETS
        .iter()
        .position(|&(f, b)| f == focus_mins && b == break_mins)
        .unwrap_or(POMO_PRESET_CUSTOM)
}

/// 根据预设胶囊索引返回 `(focus, break)` 分钟数；「自定义」返回 `None`。
pub(super) fn preset_minutes(index: usize) -> Option<(u16, u16)> {
    POMO_PRESETS.get(index).copied()
}

/// 将 ISO 星期列表（`1..=7`）转为长度为 7 的多选胶囊布尔向量；`None` 或空表视为全选（每天）。
pub(super) fn weekdays_to_flags(weekdays: Option<&[u8]>) -> Vec<bool> {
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
pub(super) fn flags_to_weekdays(flags: &[bool]) -> Option<Vec<u8>> {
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

/// 将布尔向量转为 `validate_new_reminder` 所需的星期表达式（如 `"1,3,5"` 或 `"每天"`）。
pub(super) fn flags_to_days_expr(flags: &[bool]) -> String {
    match flags_to_weekdays(flags) {
        None => "每天".to_string(),
        Some(days) => days.iter().map(u8::to_string).collect::<Vec<_>>().join(","),
    }
}

/// 生成提醒卡片的副标题规则摘要（如 `每天 10:30` / `周一、三、五 18:00` / `每 45 分钟`）。
pub(super) fn reminder_rule_summary(slot: &ReminderSlot) -> String {
    match slot {
        ReminderSlot::Existing(view) => view_rule_summary(view),
        ReminderSlot::Added(rem) => match parse_new_reminder_kind(rem) {
            whisker_platform::settings::ReminderKind::Interval {
                every_minutes,
                window: Some(win),
            } => format!("每 {every_minutes} 分钟 · {win} · 待保存"),
            whisker_platform::settings::ReminderKind::Interval {
                every_minutes,
                window: None,
            } => format!("每 {every_minutes} 分钟 · 待保存"),
            whisker_platform::settings::ReminderKind::Daily { at } => {
                let days = rem
                    .weekdays
                    .as_deref()
                    .map(format_weekdays_label)
                    .unwrap_or_else(|| "每天".to_string());
                format!("{days} {at} · 待保存")
            }
            whisker_platform::settings::ReminderKind::Once { label, .. } => {
                format!("单次 {label} · 待保存")
            }
        },
    }
}

fn view_rule_summary(view: &ReminderView) -> String {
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

/// 将提醒槽位转换为 `ui::card_list` 渲染条目。
pub(super) fn reminder_slot_to_card(slot: &ReminderSlot) -> CardItem {
    let (title, toggle_on) = match slot {
        ReminderSlot::Existing(view) => (view.text.clone(), (!view.done).then_some(view.enabled)),
        ReminderSlot::Added(rem) => (rem.text.clone(), Some(true)),
    };
    CardItem {
        title,
        subtitle: reminder_rule_summary(slot),
        toggle_on,
        action_label: Some("删".to_string()),
    }
}

/// 从已有或新增提醒槽位提取用于回填编辑器的字段：`(mode, text, every, window, at, weekday_flags)`。
pub(super) fn extract_slot_editor(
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
            whisker_platform::settings::ReminderKind::Interval {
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
            whisker_platform::settings::ReminderKind::Daily { at } => (
                1,
                rem.text.clone(),
                "45".to_string(),
                String::new(),
                at,
                weekdays_to_flags(rem.weekdays.as_deref()),
            ),
            whisker_platform::settings::ReminderKind::Once { label, .. } => (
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
pub(super) fn validate_bedtime_input(raw: &str) -> Result<Option<String>, &'static str> {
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
    use whisker_platform::settings::{NewReminder, new_daily_reminder};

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
    fn reminder_card_summary_and_backfill_extraction() {
        let daily_view = ReminderView {
            id: "r1".to_string(),
            text: "站起来活动".to_string(),
            every_minutes: 1440,
            window: Some("daily:10:30".to_string()),
            enabled: true,
            weekdays: Some(vec![1, 3, 5]),
            done: false,
        };
        let slot = ReminderSlot::Existing(daily_view);
        let card = reminder_slot_to_card(&slot);
        assert_eq!(card.title, "站起来活动");
        assert_eq!(card.subtitle, "周一、三、五 10:30");
        assert_eq!(card.toggle_on, Some(true));
        assert_eq!(card.action_label.as_deref(), Some("删"));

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
