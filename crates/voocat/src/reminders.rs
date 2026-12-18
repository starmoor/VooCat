//! 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。
//! 这里带的跨进程文件锁是通用的，`voocat mod import` 也拿它排队。
//!
//! 子模块导航：星期解析与动态标签 `format`、跨进程文件锁 `lock`。

use std::{io, path::Path, time::SystemTime};

use serde::{Deserialize, Serialize};
use whisker_core::{
    mind::{Reminder, ReminderSchedule},
    time::LocalDay,
};

mod format;
mod lock;
pub use format::{format_once_label, format_weekdays, normalize_weekdays, parse_weekdays};
#[cfg(test)]
pub(crate) use lock::LOCK_STALE_AFTER;
pub(crate) use lock::{LOCK_WAIT, acquire_lock};
#[cfg(test)]
use std::{path::PathBuf, thread, time::Duration};

/// 提醒话的上限，字数。气泡只放得下几十个字，再长在列表里也读不完。
pub const MAX_TEXT_CHARS: usize = 100;
/// 提醒表的条数上限。实例里的大模型与 mod 都能往里加，不封顶的话一个 mod 每分钟能加几十条，表只增不减，
/// 每一拍心思都要把整张表过一遍。
pub const MAX_REMINDERS: usize = 200;
/// 已确认的单次定点提醒（`once:done`）在落盘维护时的保留时长（7 天）。
pub const DONE_ONCE_RETENTION_MS: u64 = 7 * 86_400_000;

/// 存盘用的一条提醒（基础 5 字段与旧版 `reminders.json` 100% 向后兼容；新增状态字段均为可选且为空时省略）。
/// - 周期：`every_ms = N * 60_000`，`from`/`to` 为可选 `HH:MM` 时间窗；
/// - 每天定点：`every_ms = 86_400_000`，`from = Some("daily:HH:MM")`，`to = Some("daily")`；
/// - 单次定点：`every_ms = at_unix_ms`，`from = Some("once:<标签>")`，`to = Some("once" | "once:done")`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderEntry {
    pub id: String,
    pub text: String,
    /// 周期模式为间隔毫秒；单次定点模式为目标 `at_unix_ms`；每天定点为 1 天毫秒。
    pub every_ms: u64,
    /// 周期模式为起始时刻；每天定点为 `daily:HH:MM`；单次定点为 `once:<标签>`。
    pub from: Option<String>,
    /// 周期模式为结束时刻；每天定点为 `daily`；单次定点为 `once` / `once:done`。
    pub to: Option<String>,
    /// 上次触发的 Unix 毫秒时间戳（可选，仅在已触发/建基线后写入）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_ms: Option<u64>,
    /// 上次触发的本地日期 `YYYY-MM-DD`（用于每天定点跨重启同日去重）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_day: Option<String>,
    /// 单次定点确认完成的 Unix 毫秒时间戳（用于 7 天自动清理）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at_ms: Option<u64>,
    /// 稍后提醒到期 Unix 毫秒时间戳。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snooze_until_ms: Option<u64>,
    /// 是否启用该提醒；缺省为 `true`，为 `true` 时序列化省略以兼容旧版 JSON。
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// 可选重复星期列表（ISO `1..=7`，`1` = 周一、`7` = 周日），仅对 `daily` 生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<u8>>,
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

impl ReminderEntry {
    /// 构造周期提醒条目（新增可选状态字段默认为 `None`）。
    pub fn new_interval(
        id: String,
        text: String,
        every_ms: u64,
        from: Option<String>,
        to: Option<String>,
    ) -> Self {
        Self {
            id,
            text,
            every_ms,
            from,
            to,
            last_fired_ms: None,
            last_fired_day: None,
            done_at_ms: None,
            snooze_until_ms: None,
            enabled: true,
            weekdays: None,
        }
    }

    /// 构造每天定点提醒条目。
    pub fn new_daily(id: String, text: String, clock: String) -> Self {
        Self {
            id,
            text,
            every_ms: 86_400_000,
            from: Some(format!("daily:{clock}")),
            to: Some("daily".to_string()),
            last_fired_ms: None,
            last_fired_day: None,
            done_at_ms: None,
            snooze_until_ms: None,
            enabled: true,
            weekdays: None,
        }
    }

    /// 构造单次定点提醒条目。
    pub fn new_once(id: String, text: String, at_unix_ms: u64, label: String, done: bool) -> Self {
        Self {
            id,
            text,
            every_ms: at_unix_ms.max(1),
            from: Some(format!("once:{label}")),
            to: Some(if done { "once:done" } else { "once" }.to_string()),
            last_fired_ms: None,
            last_fired_day: None,
            done_at_ms: None,
            snooze_until_ms: None,
            enabled: true,
            weekdays: None,
        }
    }

    /// 附加并规范化重复星期列表（仅保留 `1..=7`，排序去重，为空置 `None`）。
    pub fn with_weekdays(mut self, weekdays: Option<Vec<u8>>) -> Self {
        self.weekdays = weekdays.as_deref().and_then(normalize_weekdays);
        self
    }

    /// 解析当前条目的调度模式。
    pub fn schedule(&self) -> ReminderSchedule {
        if let (Some(f), Some(t)) = (self.from.as_deref(), self.to.as_deref()) {
            if let Some(clock) = f.strip_prefix("daily:")
                && t == "daily"
                && let Some(at_secs) = parse_clock(clock)
            {
                return ReminderSchedule::Daily { at_secs };
            }
            if f.starts_with("once:") && (t == "once" || t == "once:done") {
                return ReminderSchedule::Once {
                    at_unix_ms: self.every_ms,
                    done: t == "once:done",
                };
            }
        }
        ReminderSchedule::Interval {
            every_ms: self.every_ms,
            from_secs: self.from.as_deref().and_then(parse_clock).unwrap_or(0),
            to_secs: self.to.as_deref().and_then(parse_clock).unwrap_or(0),
        }
    }

    /// 生成供 `ReminderView::window` 使用的展示编码字符串。
    pub fn view_window(&self) -> Option<String> {
        if let (Some(f), Some(t)) = (self.from.as_deref(), self.to.as_deref()) {
            if f.starts_with("daily:") && t == "daily" {
                return Some(f.to_string());
            }
            if let Some(label) = f.strip_prefix("once:") {
                if t == "once:done" {
                    return Some(format!("once-done:{label}"));
                }
                if t == "once" {
                    return Some(format!("once:{label}"));
                }
            }
            return Some(format!("{f}-{t}"));
        }
        None
    }

    /// 按给定本地时刻与时区偏移生成 `ReminderView::window`：单次提醒用 `format_once_label` 动态生成标签。
    pub fn view_window_at(&self, now_unix_ms: u64, offset_secs: i32) -> Option<String> {
        if let (Some(f), Some(t)) = (self.from.as_deref(), self.to.as_deref())
            && f.starts_with("once:")
            && (t == "once" || t == "once:done")
        {
            let label = format_once_label(self.every_ms, now_unix_ms, offset_secs);
            return Some(if t == "once:done" {
                format!("once-done:{label}")
            } else {
                format!("once:{label}")
            });
        }
        self.view_window()
    }

    pub fn to_reminder(&self) -> Reminder {
        Reminder::with_schedule(self.id.clone(), self.text.clone(), self.schedule())
            .with_state(
                self.last_fired_ms,
                self.last_fired_day.as_deref().and_then(parse_local_day),
            )
            .with_enabled(self.enabled)
            .with_weekdays(self.weekdays.as_deref())
            .with_snooze_until(self.snooze_until_ms)
    }
}

/// 将 `LocalDay` 格式化为 `"YYYY-MM-DD"`。
pub fn format_local_day(day: LocalDay) -> String {
    day.dashed()
}

/// 将 `"YYYY-MM-DD"` 解析为 `LocalDay`；格式不合法时返回 `None`。
pub fn parse_local_day(text: &str) -> Option<LocalDay> {
    let mut parts = text.trim().split('-');
    let y: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || y > 9999 {
        return None;
    }
    Some(LocalDay(y * 10_000 + m * 100 + d))
}

/// 自动清理超过 7 天的 `once:done` 条目；对旧版缺少 `done_at_ms` 的 `once:done` 回填当前时间并暂留。
/// 返回 `true` 表示表有改动需要落盘。
pub fn prune_done_once(entries: &mut Vec<ReminderEntry>, now_unix_ms: u64) -> bool {
    let mut changed = false;
    entries.retain_mut(|e| {
        if e.to.as_deref() != Some("once:done") {
            return true;
        }
        match e.done_at_ms {
            None => {
                e.done_at_ms = Some(now_unix_ms);
                changed = true;
                true
            }
            Some(done_at) => {
                if now_unix_ms.saturating_sub(done_at) >= DONE_ONCE_RETENTION_MS {
                    changed = true;
                    false
                } else {
                    true
                }
            }
        }
    });
    changed
}

/// 读提醒表。文件不存在当作空表。只读不锁：写的人是整份改名换上去的，读到的要么是旧的要么是新的。
pub fn load(path: &Path) -> io::Result<Vec<ReminderEntry>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut entries: Vec<ReminderEntry> = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("提醒表读不出来：{e}")))?;
    // 命令行加提醒时已经验过时刻，手改文件可能写坏。坏了就报出来，不悄悄当零点，否则提醒会在另一个时间段响。
    for entry in &mut entries {
        entry.weekdays = entry.weekdays.as_deref().and_then(normalize_weekdays);
        if entry.every_ms == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("提醒表读不出来：{} 的 every_ms 是零", entry.id),
            ));
        }
        if let (Some(f), Some(t)) = (entry.from.as_deref(), entry.to.as_deref()) {
            if let Some(clock) = f.strip_prefix("daily:")
                && t == "daily"
            {
                if parse_clock(clock).is_none() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("提醒表读不出来：{} 的 daily 时刻非法：{clock}", entry.id),
                    ));
                }
                continue;
            }
            if f.starts_with("once:") && (t == "once" || t == "once:done") {
                continue;
            }
        }
        for (name, clock) in [("from", &entry.from), ("to", &entry.to)] {
            if let Some(clock) = clock
                && parse_clock(clock).is_none()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("提醒表读不出来：{} 的 {name} 不是时刻：{clock}", entry.id),
                ));
            }
        }
        if entry.from.is_some() != entry.to.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "提醒表读不出来：{} 的 from 与 to 必须同时填写或同时省略",
                    entry.id
                ),
            ));
        }
    }
    Ok(entries)
}

/// 在锁里读、改、写一遍提醒表。`change` 拿到此刻盘上的表，改完原样写回。
/// 实例里的大模型与命令行同时改这张表时，一个改完另一个再改，谁也不盖掉谁。
/// 要改这张表就走这里，别自己读了再写：两步之间没锁，别人刚写进去的会被整份盖掉。
pub fn update<T>(
    path: &Path,
    change: impl FnOnce(&mut Vec<ReminderEntry>) -> io::Result<T>,
) -> io::Result<T> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let _lock = acquire_lock(path, LOCK_WAIT)?;
    let mut entries = load(path)?;
    let before = entries.clone();
    let value = change(&mut entries)?;
    // 满了就不写盘，表原样留着。命令行加与大模型加都从这里报出来。
    if entries.len() > MAX_REMINDERS {
        return Err(io::Error::other(format!(
            "提醒表最多 {MAX_REMINDERS} 条，先删几条再加"
        )));
    }
    if entries != before {
        write(path, &entries)?;
    }
    Ok(value)
}

/// 落盘，先写临时文件再改名。调用方要拿着锁。话在这里再清洗一遍：大模型给的、手改文件里的都从这儿过。
fn write(path: &Path, entries: &[ReminderEntry]) -> io::Result<()> {
    let entries: Vec<ReminderEntry> = entries
        .iter()
        .map(|e| ReminderEntry {
            text: clamp_text(&e.text),
            weekdays: e.weekdays.as_deref().and_then(normalize_weekdays),
            ..e.clone()
        })
        .collect();
    let text =
        serde_json::to_string_pretty(&entries).map_err(|e| io::Error::other(e.to_string()))?;
    crate::settings::atomic_write(path, text.as_bytes())
}

/// 给新提醒起一个没用过的编号：时间戳的低几位，同一秒内连加几条就再加个序号。
/// 要在 `update` 的改动函数里调，看到的才是此刻盘上的表。
pub fn fresh_id(entries: &[ReminderEntry]) -> String {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() % 100_000)
        .unwrap_or(0);
    let mut id = format!("r{stamp}");
    let mut n = 1u64;
    while entries.iter().any(|e| e.id == id) {
        id = format!("r{stamp}-{n}");
        n = n.saturating_add(1);
    }
    id
}

/// 把一段话整理成一行：换行与多余空白并成一个空格，控制字符与看不见的方向控制符去掉。
/// 提醒话与猫说的话共用。它们会进文件、终端与大模型的提示词，这些东西进去要么乱码，要么把终端的显示搅乱。
/// 先断词再去控制字符：反过来做会把换行直接删掉，两头的字粘在一起。
pub fn clean_text(raw: &str) -> String {
    let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars()
        .filter(|c| !c.is_control() && !invisible(*c))
        .collect()
}

/// 清洗后还超过上限的截掉。命令行与工具那边会先拦下，这里兜的是手改文件里的。
fn clamp_text(raw: &str) -> String {
    let text = clean_text(raw);
    if text.chars().count() > MAX_TEXT_CHARS {
        text.chars().take(MAX_TEXT_CHARS).collect()
    } else {
        text
    }
}

/// 零宽字符与双向控制符。它们不显示，却能让同一句话在不同地方看起来不一样。
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{FEFF}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// `45m`、`2h`、`90`、`1h30m` 都认，单位缺省是分钟。
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let mut total_min: u64 = 0;
    let mut number = String::new();
    let mut saw_unit = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        let unit = match ch {
            'h' => 60,
            'm' => 1,
            _ => return None,
        };
        let value: u64 = number.parse().ok()?;
        if value > 100_000 {
            return None;
        }
        total_min = total_min.checked_add(value.checked_mul(unit)?)?;
        number.clear();
        saw_unit = true;
    }
    if !number.is_empty() {
        if saw_unit {
            return None;
        }
        let value: u64 = number.parse().ok()?;
        if value > 100_000 {
            return None;
        }
        total_min = total_min.checked_add(value)?;
    }
    (total_min > 0).then(|| total_min.checked_mul(60_000))?
}

/// `9:00` 或 `09:30` 换成自零点起的秒数。
pub fn parse_clock(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let hours: u32 = h.parse().ok()?;
    let minutes: u32 = m.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60)
}

/// 自零点起的秒数换成 `9:00` 这样的写法。
pub fn format_clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

#[cfg(test)]
mod tests;
