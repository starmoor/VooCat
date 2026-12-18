//! 设置面板「定时提醒」的时间解析、单次目标推算与新增提醒参数校验。

use whisker_platform::settings::{
    NewReminder, new_daily_reminder, new_once_reminder, parse_weekdays_input,
};

pub(in crate::settings_dialog) const REM_MODE_INTERVAL: usize = 0;
pub(in crate::settings_dialog) const REM_MODE_DAILY: usize = 1;
pub(in crate::settings_dialog) const REM_MODE_ONCE: usize = 2;

/// 解析 `HH:MM`（兼容中文冒号与单位数小时），返回 `(hour, minute)`。
pub(in crate::settings_dialog) fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let normalized = raw.trim().replace('：', ":");
    let (h_str, m_str) = normalized.split_once(':')?;
    let h: u32 = h_str.trim().parse().ok()?;
    let m: u32 = m_str.trim().parse().ok()?;
    (h < 24 && m < 60).then_some((h, m))
}

/// 解析单次提醒的相对分钟数（如 `30`、`30m`、`30分`、`30分钟`、`30分钟后`），范围 `1..=10080`。
pub(in crate::settings_dialog) fn parse_once_minutes(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let num = trimmed
        .strip_suffix("分钟后")
        .or_else(|| trimmed.strip_suffix("分钟"))
        .or_else(|| trimmed.strip_suffix("分后"))
        .or_else(|| trimmed.strip_suffix('分'))
        .or_else(|| trimmed.strip_suffix("min"))
        .or_else(|| trimmed.strip_suffix("MIN"))
        .or_else(|| trimmed.strip_suffix('m'))
        .or_else(|| trimmed.strip_suffix('M'))
        .unwrap_or(trimmed)
        .trim();
    let mins: u64 = num.parse().ok()?;
    (1..=10_080).contains(&mins).then_some(mins)
}

/// 解析单次定点提醒输入，支持 `HH:MM`（今日已过则顺延明日）或 `N 分钟后`。
/// 返回 `(显示标签, 目标 unix_ms)`。
pub(in crate::settings_dialog) fn resolve_once_target(
    raw: &str,
    now_unix_ms: u64,
    offset_secs: i32,
) -> Option<(String, u64)> {
    if let Some((h, m)) = parse_hhmm(raw) {
        let local_secs = (now_unix_ms / 1000) as i64 + i64::from(offset_secs);
        let day_secs = local_secs.rem_euclid(86_400);
        let target_secs = i64::from(h * 3600 + m * 60);
        let (delta_secs, label) = if target_secs > day_secs {
            (target_secs - day_secs, format!("{h:02}:{m:02}"))
        } else {
            (
                86_400 - day_secs + target_secs,
                format!("明天 {h:02}:{m:02}"),
            )
        };
        let target_ms = now_unix_ms.saturating_add((delta_secs as u64).saturating_mul(1000));
        return Some((label, target_ms));
    }
    let mins = parse_once_minutes(raw)?;
    let target_ms = now_unix_ms.saturating_add(mins.saturating_mul(60_000));
    let local_target = (target_ms / 1000) as i64 + i64::from(offset_secs);
    let day_secs = local_target.rem_euclid(86_400);
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    Some((format!("{h:02}:{m:02}"), target_ms))
}

/// 校验并构造新增提醒条目；非法输入返回面向用户的中文提示，提醒文本统一 `trim()`。
#[allow(clippy::too_many_arguments)]
pub(in crate::settings_dialog) fn validate_new_reminder(
    mode: usize,
    text: &str,
    at_raw: &str,
    days_raw: &str,
    every_raw: &str,
    window_raw: &str,
    now_unix_ms: u64,
    offset_secs: i32,
) -> Result<NewReminder, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err("请先填写提醒内容");
    }
    match mode {
        REM_MODE_DAILY => {
            let Some((h, m)) = parse_hhmm(at_raw) else {
                return Err("请输入每天时间，如 09:30");
            };
            let days_trimmed = days_raw.trim();
            let weekdays = if days_trimmed.is_empty() {
                None
            } else {
                let parsed = parse_weekdays_input(days_trimmed)
                    .map_err(|_| "星期格式如 工作日、1,3,5、mon-fri")?;
                (!parsed.is_empty()).then_some(parsed)
            };
            Ok(
                new_daily_reminder(text.to_string(), format!("{h:02}:{m:02}"))
                    .with_weekdays(weekdays),
            )
        }
        REM_MODE_ONCE => {
            let Some((label, at_unix_ms)) = resolve_once_target(at_raw, now_unix_ms, offset_secs)
            else {
                return Err("请输入 14:30 或 30m（1–10080 分）");
            };
            Ok(new_once_reminder(text.to_string(), label, at_unix_ms))
        }
        _ => {
            let every = every_raw.trim().parse::<u64>().unwrap_or(0);
            if !(1..=1440).contains(&every) {
                return Err("间隔需为 1–1440 分钟");
            }
            let window = window_raw.trim();
            let (from, to) = if window.is_empty() {
                (None, None)
            } else {
                let Some((a, b)) = window.split_once('-') else {
                    return Err("时段格式 09:00-18:00，留空为全天");
                };
                let (Some((fh, fm)), Some((th, tm))) = (parse_hhmm(a), parse_hhmm(b)) else {
                    return Err("时段格式 09:00-18:00，留空为全天");
                };
                (
                    Some(format!("{fh:02}:{fm:02}")),
                    Some(format!("{th:02}:{tm:02}")),
                )
            };
            Ok(NewReminder {
                text: text.to_string(),
                every_minutes: every,
                from,
                to,
                weekdays: None,
            })
        }
    }
}
