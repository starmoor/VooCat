//! 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。
//! 这里带的跨进程文件锁是通用的，`voocat mod import` 也拿它排队。

use std::{
    io::{self, Write as _},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};
use whisker_core::mind::Reminder;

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

/// 存盘用的一条提醒。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderEntry {
    pub id: String,
    pub text: String,
    /// 间隔，毫秒。
    pub every_ms: u64,
    /// 只在这个本地时间段内提醒，`9:00` 这样的字符串。None 表示不限。
    pub from: Option<String>,
    pub to: Option<String>,
}

impl ReminderEntry {
    pub fn to_reminder(&self) -> Reminder {
        Reminder {
            id: self.id.clone(),
            text: self.text.clone(),
            every_ms: self.every_ms,
            from_secs: self.from.as_deref().and_then(parse_clock).unwrap_or(0),
            to_secs: self.to.as_deref().and_then(parse_clock).unwrap_or(0),
        }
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
        // 间隔为零等于每拍都到点：内核按表的顺序取第一条到点的，它会独占猫的说话，喝水提醒再也轮不上。
        // 命令行与工具都不收零，只有手改才会出现。
        if entry.every_ms == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("提醒表读不出来：{} 的 every_ms 是零", entry.id),
            ));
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
mod cases {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("voocat-reminders-{tag}-{}", std::process::id()))
    }

    fn entry(id: &str, text: &str) -> ReminderEntry {
        ReminderEntry {
            id: id.into(),
            text: text.into(),
            every_ms: 3_600_000,
            from: None,
            to: None,
        }
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("45m"), Some(45 * 60_000));
        assert_eq!(parse_duration("2h"), Some(120 * 60_000));
        assert_eq!(parse_duration("90"), Some(90 * 60_000));
        assert_eq!(parse_duration("1h30m"), Some(90 * 60_000));
        assert_eq!(parse_duration(" 1H30M "), Some(90 * 60_000));
        assert_eq!(parse_duration("0"), None);
        // 缺数字、小数、带正负号、中间夹空格都不认，不猜用户的意思。
        assert_eq!(
            (
                parse_duration("abc"),
                parse_duration("1x"),
                parse_duration("m"),
                parse_duration("h30"),
                parse_duration("1.5h"),
                parse_duration("+45m"),
                parse_duration("1h 30m"),
                parse_duration("1h30"),
                parse_duration("45mm"),
            ),
            (None, None, None, None, None, None, None, None, None)
        );
        // 合法超大段累加不会 panic 溢出（检查 saturating/checked 路径）。
        assert_eq!(parse_duration("100001m"), None);
    }

    #[test]
    fn clocks() {
        assert_eq!(parse_clock("9:00"), Some(9 * 3600));
        assert_eq!(parse_clock("09:30"), Some(9 * 3600 + 1800));
        assert_eq!(parse_clock(" 9:0 "), Some(9 * 3600));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("9:60"), None);
        assert_eq!(parse_clock("nine"), None);
        // 缺小时、缺分钟、多一段都不认。
        assert_eq!(
            (parse_clock("9"), parse_clock(":30"), parse_clock("9:00:00")),
            (None, None, None)
        );
    }

    #[test]
    fn bad_clock_in_the_file_is_reported_not_zeroed() {
        let path = temp_dir("bad").with_extension("json");
        let _ = std::fs::remove_file(&path);
        std::fs::write(
            &path,
            r#"[{"id":"r7","text":"站起来","every_ms":3600000,"from":"9h00","to":null}]"#,
        )
        .unwrap();
        let err = load(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(
            err.to_string().contains("r7") && err.to_string().contains("9h00"),
            "{err}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn zero_interval_in_the_file_is_reported() {
        let path = temp_dir("zero").with_extension("json");
        let _ = std::fs::remove_file(&path);
        // 手改成零间隔：不拦的话这条提醒每个冷静期一到就响，后面的喝水提醒永远排不上。
        std::fs::write(
            &path,
            r#"[{"id":"r7","text":"站起来","every_ms":0,"from":null,"to":null}]"#,
        )
        .unwrap();
        let err = load(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(
            err.to_string().contains("r7") && err.to_string().contains("every_ms"),
            "{err}"
        );
        // 正常间隔的不受影响。
        std::fs::write(
            &path,
            r#"[{"id":"r7","text":"站起来","every_ms":60000,"from":null,"to":null}]"#,
        )
        .unwrap();
        assert_eq!(load(&path).unwrap().len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn entries_round_trip() {
        let dir = temp_dir("roundtrip");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("reminders.json");
        assert!(load(&path).unwrap().is_empty());
        let entries = vec![ReminderEntry {
            id: "r1".into(),
            text: "看看远处".into(),
            every_ms: 3_600_000,
            from: Some("9:00".into()),
            to: Some("18:00".into()),
        }];
        update(&path, |list| {
            list.extend(entries.iter().cloned());
            Ok(())
        })
        .unwrap();
        assert_eq!(load(&path).unwrap(), entries);
        let reminder = entries[0].to_reminder();
        assert_eq!(
            (reminder.from_secs, reminder.to_secs),
            (9 * 3600, 18 * 3600)
        );
        // 什么都没改就不写盘，文件的修改时刻不变。
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        update(&path, |_| Ok(())).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
        // 改动函数报错时什么都不写，错误原样带出去，锁也放掉。
        let err = update(&path, |_| Err::<(), _>(io::Error::other("不想改"))).unwrap_err();
        assert_eq!(err.to_string(), "不想改");
        assert_eq!(load(&path).unwrap(), entries);
        assert!(!path.with_extension("lock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_writers_each_keep_their_entry() {
        let dir = temp_dir("lock");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("reminders.json");
        let mut writers = Vec::new();
        for i in 0..6 {
            let path = path.clone();
            writers.push(thread::spawn(move || {
                update(&path, |entries| {
                    // 改的时候歇一会儿，把持锁的窗口拉长。没有锁的话，后写的必然盖掉先写的。
                    thread::sleep(Duration::from_millis(30));
                    entries.push(entry(&format!("r{i}"), "喝水"));
                    Ok(())
                })
            }));
        }
        for writer in writers {
            writer.join().unwrap().unwrap();
        }
        let mut ids: Vec<String> = load(&path).unwrap().into_iter().map(|e| e.id).collect();
        ids.sort();
        assert_eq!(ids, ["r0", "r1", "r2", "r3", "r4", "r5"]);
        // 锁用完就放，不留文件。
        assert!(!path.with_extension("lock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_lock_is_cleared_and_a_fresh_one_is_not() {
        let dir = temp_dir("stale");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("reminders.json");
        let lock = path.with_extension("lock");
        // 拿着锁的进程死掉后会留下文件。放够久的当成死的清掉，不让它一直拦着。
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&lock, "123 0").unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&lock).unwrap();
        file.set_modified(SystemTime::now() - LOCK_STALE_AFTER - Duration::from_secs(1))
            .unwrap();
        drop(file);
        update(&path, |entries| {
            entries.push(entry("r1", "喝水"));
            Ok(())
        })
        .unwrap();
        assert_eq!(load(&path).unwrap().len(), 1);
        // 刚建的锁是有人正拿着：等不到就报错，不硬闯，锁文件原样留着。
        std::fs::write(&lock, "123 0").unwrap();
        let err = acquire_lock(&path, Duration::from_millis(100)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
        assert!(err.to_string().contains("被别的进程占着"), "{err}");
        assert!(lock.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_becomes_one_clean_line() {
        assert_eq!(
            clean_text("  起来\r\n喝水\t 顺便走走 "),
            "起来 喝水 顺便走走"
        );
        // 退格键、换行转义不了终端：控制字符整个去掉，剩下的照留。
        assert_eq!(clean_text("看\u{1b}[31m远处\u{7f}\u{8}"), "看[31m远处");
        assert_eq!(clean_text("记\u{200B}\u{202E}得"), "记得");
        assert_eq!(clean_text(" \n\u{1} "), "");
        // 波斯语与表情里的连写符是要用的，留着。
        assert_eq!(clean_text("می\u{200C}روم"), "می\u{200C}روم");
        assert_eq!(
            clamp_text(&"长".repeat(MAX_TEXT_CHARS + 50))
                .chars()
                .count(),
            MAX_TEXT_CHARS
        );
    }

    #[test]
    fn whatever_goes_to_disk_is_cleaned() {
        // 大模型给的与手改文件里的都从 write 过一遍，坏字符与超长的话不落盘。
        let dir = temp_dir("clean");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("reminders.json");
        let long = "长".repeat(MAX_TEXT_CHARS + 50);
        update(&path, |entries| {
            entries.push(entry("r1", &long));
            entries.push(entry("r2", "看\ndrink\n远处\u{1}"));
            Ok(())
        })
        .unwrap();
        let entries = load(&path).unwrap();
        assert_eq!(entries[0].text.chars().count(), MAX_TEXT_CHARS);
        assert_eq!(entries[1].text, "看 drink 远处");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_ids_skip_taken_ones() {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs() % 100_000)
            .unwrap_or(0);
        // 调用前后可能跨过一秒，两个时间戳的编号都先占上。
        let mut entries = Vec::new();
        for s in [stamp, (stamp + 1) % 100_000] {
            entries.push(entry(&format!("r{s}"), "a"));
            entries.push(entry(&format!("r{s}-1"), "b"));
        }
        let id = fresh_id(&entries);
        assert!(id.ends_with("-2"), "{id}");
        // 表里没有撞的就直接用时间戳，不带序号。
        let plain = fresh_id(&[]);
        assert!(plain.starts_with('r') && !plain.contains('-'), "{plain}");
    }

    #[test]
    fn the_table_refuses_to_grow_past_the_cap() {
        let dir = std::env::temp_dir().join(format!("voocat-rem-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("reminders.json");
        let filled: Vec<ReminderEntry> = (0..MAX_REMINDERS)
            .map(|index| entry(&format!("r{index}"), "a"))
            .collect();
        write(&path, &filled).unwrap();
        // 满了再加就报错，盘上的表原样留着。命令行加大模型加都走这一条路。
        let err = update(&path, |entries| {
            entries.push(entry("r-new", "b"));
            Ok(())
        })
        .unwrap_err();
        assert!(err.to_string().contains("最多"), "{err}");
        assert_eq!(load(&path).unwrap().len(), MAX_REMINDERS, "满了就不写盘");
        // 删一条再加就行。
        update(&path, |entries| {
            entries.pop();
            Ok(())
        })
        .unwrap();
        update(&path, |entries| {
            entries.push(entry("r-new", "b"));
            Ok(())
        })
        .unwrap();
        assert_eq!(load(&path).unwrap().len(), MAX_REMINDERS);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
