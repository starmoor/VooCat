//! 提醒星期规范化、解析、中文格式化与单次提醒动态展示标签纯函数。

use whisker_core::time::{UnixMs, local_parts};

use super::format_clock;

/// 规范化重复星期列表：仅保留 ISO `1..=7`（`1` = 周一、`7` = 周日），升序去重，为空返回 `None`。
pub fn normalize_weekdays(days: &[u8]) -> Option<Vec<u8>> {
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
pub fn parse_weekdays(raw: &str) -> Result<Vec<u8>, String> {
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
    Ok(normalize_weekdays(&out).unwrap_or_default())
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
pub fn format_weekdays(days: &[u8]) -> String {
    let Some(norm) = normalize_weekdays(days) else {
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

/// 按 `at_unix_ms` 与本地时区偏移 `offset_secs` 相对 `now_unix_ms` 动态格式化单次提醒标签：
/// `今天 HH:MM`、`明天 HH:MM`、同年 `MM-DD HH:MM`、跨年 `YYYY-MM-DD HH:MM`。
pub fn format_once_label(at_unix_ms: u64, now_unix_ms: u64, offset_secs: i32) -> String {
    let (target_day, target_time) = local_parts(UnixMs(at_unix_ms), offset_secs);
    let (now_day, _) = local_parts(UnixMs(now_unix_ms), offset_secs);
    let hhmm = format_clock(target_time.0);
    if target_day == now_day {
        return format!("今天 {hhmm}");
    }
    if target_day.epoch_days() == now_day.epoch_days() + 1 {
        return format!("明天 {hhmm}");
    }
    let ty = target_day.0 / 10_000;
    let tm = target_day.0 / 100 % 100;
    let td = target_day.0 % 100;
    let ny = now_day.0 / 10_000;
    if ty == ny {
        format!("{tm:02}-{td:02} {hhmm}")
    } else {
        format!("{ty:04}-{tm:02}-{td:02} {hhmm}")
    }
}
