//! 提醒星期规范化、解析、中文格式化与单次提醒动态展示标签纯函数。

use whisker_core::time::{UnixMs, local_parts};
use whisker_platform::settings::{
    format_weekdays_label, normalize_weekdays_input, parse_weekdays_input,
};

use super::format_clock;

/// 规范化重复星期列表：仅保留 ISO `1..=7`（`1` = 周一、`7` = 周日），升序去重，为空返回 `None`。
pub fn normalize_weekdays(days: &[u8]) -> Option<Vec<u8>> {
    normalize_weekdays_input(days)
}

/// 解析星期表达式：
/// - `weekdays` / `workdays` / `工作日` → `[1, 2, 3, 4, 5]`
/// - `weekend` / `weekends` / `周末` → `[6, 7]`
/// - `daily` / `everyday` / `每天` → `[]`（表示每天）
/// - 逗号分隔数字 `1,3,5`、英文缩写 `mon,wed,fri` 及区间 `mon-fri` / `1-5`。
pub fn parse_weekdays(raw: &str) -> Result<Vec<u8>, String> {
    parse_weekdays_input(raw)
}

/// 将 ISO 星期列表格式化为中文标签：`1..=5` → `工作日`，`6,7` → `周末`，空或全周 → `每天`，其余 → `周一、三、五`。
pub fn format_weekdays(days: &[u8]) -> String {
    format_weekdays_label(days)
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
