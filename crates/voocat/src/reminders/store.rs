//! 手动定时提醒 JSON 表的校验读取、跨进程加锁原子更新、7 天清理与新编号生成。

use std::{io, path::Path, time::SystemTime};

use super::{
    DONE_ONCE_RETENTION_MS, LOCK_WAIT, MAX_REMINDERS, ReminderEntry, acquire_lock, clamp_text,
    normalize_weekdays, parse_clock,
};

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
pub(super) fn write(path: &Path, entries: &[ReminderEntry]) -> io::Result<()> {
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
