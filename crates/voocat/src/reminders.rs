//! 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。
//! 这里带的跨进程文件锁是通用的，`voocat mod import` 也拿它排队。

use std::{
    io::{self, Write as _},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};
use whisker_core::mind::{Reminder, ReminderSchedule};

/// 提醒话的上限，字数。气泡只放得下几十个字，再长在列表里也读不完。
pub const MAX_TEXT_CHARS: usize = 100;
/// 提醒表的条数上限。实例里的大模型与 mod 都能往里加，不封顶的话一个 mod 每分钟能加几十条，表只增不减，
/// 每一拍心思都要把整张表过一遍。
pub const MAX_REMINDERS: usize = 200;
/// 等锁的上限。持锁的一圈只是读写一个小文件，正常几毫秒。
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(3);
/// 锁文件放了这么久还在，算拿着它的进程死掉了。
pub(crate) const LOCK_STALE_AFTER: Duration = Duration::from_secs(30);
const LOCK_POLL: Duration = Duration::from_millis(20);

/// 存盘用的一条提醒（保持 5 字段结构与旧版 `reminders.json` 100% 向后兼容）。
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
}

impl ReminderEntry {
    /// 构造每天定点提醒条目。
    pub fn new_daily(id: String, text: String, clock: String) -> Self {
        Self {
            id,
            text,
            every_ms: 86_400_000,
            from: Some(format!("daily:{clock}")),
            to: Some("daily".to_string()),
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
        }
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

    pub fn to_reminder(&self) -> Reminder {
        Reminder::with_schedule(self.id.clone(), self.text.clone(), self.schedule())
    }
}

/// 读提醒表。文件不存在当作空表。只读不锁：写的人是整份改名换上去的，读到的要么是旧的要么是新的。
pub fn load(path: &Path) -> io::Result<Vec<ReminderEntry>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let entries: Vec<ReminderEntry> = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("提醒表读不出来：{e}")))?;
    // 命令行加提醒时已经验过时刻，手改文件可能写坏。坏了就报出来，不悄悄当零点，否则提醒会在另一个时间段响。
    for entry in &entries {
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
            ..e.clone()
        })
        .collect();
    let text =
        serde_json::to_string_pretty(&entries).map_err(|e| io::Error::other(e.to_string()))?;
    crate::settings::atomic_write(path, text.as_bytes())
}

/// 提醒表的跨进程锁：同目录下的 `reminders.lock`，原子地建得出文件就是拿到了。
#[derive(Debug)]
pub(crate) struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// 拿锁，最多等 `wait`。拿锁的进程死掉会留下文件，所以文件放了太久就当成死的清掉。
pub(crate) fn acquire_lock(path: &Path, wait: Duration) -> io::Result<Lock> {
    let lock_path = path.with_extension("lock");
    let deadline = Instant::now() + wait;
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                // 留一行是谁、什么时候拿的，锁出问题时给人看。
                let stamp = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                // 没写成就把锁放掉再报，不然留下一个锁文件拦住后面的人。
                if let Err(e) = writeln!(file, "{} {stamp}", std::process::id()) {
                    drop(file);
                    let _ = std::fs::remove_file(&lock_path);
                    return Err(e);
                }
                return Ok(Lock(lock_path));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => break_if_stale(&lock_path),
            Err(e) => return Err(e),
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                format!(
                    "{} 被别的进程占着，等了 {} 毫秒没放",
                    lock_path.display(),
                    wait.as_millis()
                ),
            ));
        }
        thread::sleep(LOCK_POLL);
    }
}

/// 锁文件太老就清掉。改名是原子的：几个等待者同时判定过期，只有一个改得动，
/// 其余的发现文件没了，回去重试时要么拿到锁，要么撞上新持有者。
/// 改完再对一下文件的修改时刻，改走的若不是刚才看到的那个旧锁，说明中间有人刚拿到，原样放回去。
fn break_if_stale(lock_path: &Path) {
    let Ok(modified) = std::fs::metadata(lock_path).and_then(|meta| meta.modified()) else {
        return;
    };
    // 修改时刻在未来（系统时间被往回调过）不算老。
    let Ok(age) = modified.elapsed() else {
        return;
    };
    if age < LOCK_STALE_AFTER {
        return;
    }
    let junk = lock_path.with_extension(format!(
        "lock.old-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    if std::fs::rename(lock_path, &junk).is_err() {
        return;
    }
    let still_the_old_one = std::fs::metadata(&junk)
        .and_then(|meta| meta.modified())
        .is_ok_and(|seen| seen == modified);
    if still_the_old_one {
        let _ = std::fs::remove_file(&junk);
    } else {
        let _ = std::fs::rename(&junk, lock_path);
    }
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
