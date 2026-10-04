//! 使用记录的落盘与读回：按天一个 JSONL 文件，每行一个焦点时段。只有传感器中枢往里写。
//! 读的时候容忍坏行，跳过并计数，不让一行坏数据毁掉一整天的统计。

use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};
use whisker_core::time::{LocalDay, UnixMs, local_parts};

use whisker_core::{apps::Category, perceive::FocusSpan};

/// 落盘的一行。类目存标签，读回来按标签还原。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanRecord {
    /// 时段起点，墙钟毫秒。
    pub t: u64,
    pub ms: u64,
    pub app: String,
    pub cat: String,
    pub title: String,
}

pub struct UsageLog {
    dir: PathBuf,
    day: Option<LocalDay>,
    writer: Option<BufWriter<File>>,
}

impl UsageLog {
    /// 打开或建出目录。文件到第一次写入时才打开。
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<UsageLog> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(UsageLog {
            dir,
            day: None,
            writer: None,
        })
    }

    fn file_for(&self, day: LocalDay) -> PathBuf {
        self.dir.join(format!("usage-{}.jsonl", day.dashed()))
    }

    /// 追加一个时段。跨过午夜自动换文件。`offset_secs` 是本地时区偏移。
    pub fn append(&mut self, span: &FocusSpan, offset_secs: i32) -> io::Result<()> {
        let (day, _) = local_parts(span.start, offset_secs);
        if self.day != Some(day) {
            self.writer = None;
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.file_for(day))?;
            self.writer = Some(BufWriter::new(file));
            self.day = Some(day);
        }
        let record = SpanRecord {
            t: span.start.0,
            ms: span.duration_ms(),
            app: span.app.clone(),
            cat: span.category.label().to_string(),
            title: span.title.clone(),
        };
        let line = serde_json::to_string(&record)
            .map_err(|e| io::Error::other(format!("使用记录序列化失败：{e}")))?;
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| io::Error::other("使用记录文件没有打开"))?;
        if let Err(e) = writer
            .write_all(line.as_bytes())
            .and_then(|()| writer.write_all(b"\n"))
            .and_then(|()| writer.flush())
        {
            self.writer = None;
            self.day = None;
            return Err(e);
        }
        Ok(())
    }

    /// 读回某一天。坏行跳过，数量在第二项里。
    pub fn read(&self, day: LocalDay) -> io::Result<(Vec<FocusSpan>, u32)> {
        let path = self.file_for(day);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
            Err(e) => return Err(e),
        };
        let mut spans = Vec::new();
        let mut bad = 0u32;
        for line in BufReader::new(file).lines() {
            let line = match line {
                Ok(line) => line,
                Err(_) => {
                    bad = bad.saturating_add(1);
                    continue;
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<SpanRecord>(&line) {
                Ok(record) => {
                    if let Some(category) = Category::from_label(&record.cat) {
                        spans.push(FocusSpan {
                            app: record.app,
                            category,
                            title: record.title,
                            start: UnixMs(record.t),
                            end: UnixMs(record.t.saturating_add(record.ms)),
                        });
                    } else {
                        bad = bad.saturating_add(1);
                    }
                }
                Err(_) => bad = bad.saturating_add(1),
            }
        }
        Ok((spans, bad))
    }

    /// 删掉 `first_kept` 这一天之前的记录，返回删掉的文件数。文件名不合规的一律不动，
    /// 删不掉的跳过不计，清理旧文件不值得让启动失败。
    pub fn prune_before(&self, first_kept: LocalDay) -> io::Result<u32> {
        let mut removed = 0u32;
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e),
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            let is_old =
                parse_day(&entry.file_name().to_string_lossy()).is_some_and(|day| day < first_kept);
            if is_old && std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// 从 `usage-2026-12-15.jsonl` 这样的文件名里取日期。必须严格匹配 `YYYY-MM-DD` 十个 ASCII 字符，
/// 格式不对的不是自己写的文件，清旧文件时不碰。
fn parse_day(name: &str) -> Option<LocalDay> {
    let stem = name.strip_prefix("usage-")?.strip_suffix(".jsonl")?;
    let b = stem.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b[0..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let mut ymd = 0u32;
    for &c in b {
        if c != b'-' {
            ymd = ymd * 10 + u32::from(c - b'0');
        }
    }
    Some(LocalDay(ymd))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试用的临时目录，离开作用域就删，断言失败也不留垃圾。
    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_dir(tag: &str) -> TempDir {
        let dir =
            std::env::temp_dir().join(format!("voocat-usage-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        TempDir(dir)
    }

    fn span(app: &str, category: Category, start: u64, ms: u64, title: &str) -> FocusSpan {
        FocusSpan {
            app: app.into(),
            category,
            title: title.into(),
            start: UnixMs(start),
            end: UnixMs(start + ms),
        }
    }

    // 2026-12-14 16:30:00 UTC，北京时间已是 12-15 零点半。
    const BEIJING_MIDNIGHT: u64 = 1_797_265_800_000;

    #[test]
    fn append_and_read_round_trip() {
        let dir = temp_dir("roundtrip");
        let mut log = UsageLog::open(&dir.0).unwrap();
        log.append(
            &span(
                "VS Code",
                Category::Work,
                BEIJING_MIDNIGHT,
                60_000,
                "main.rs",
            ),
            8 * 3600,
        )
        .unwrap();
        log.append(
            &span(
                "Chrome",
                Category::Media,
                BEIJING_MIDNIGHT + 60_000,
                30_000,
                "视频",
            ),
            8 * 3600,
        )
        .unwrap();
        let (spans, bad) = log.read(LocalDay(20_261_215)).unwrap();
        assert_eq!(bad, 0);
        assert_eq!(spans.len(), 2);
        assert_eq!(
            spans[0],
            span(
                "VS Code",
                Category::Work,
                BEIJING_MIDNIGHT,
                60_000,
                "main.rs"
            )
        );
        assert_eq!(spans[1].category, Category::Media);
        assert_eq!(spans[1].duration_ms(), 30_000);
        let summary = whisker_core::usage::summarize(&log.read(LocalDay(20_261_215)).unwrap().0);
        assert_eq!(summary.focused_ms, 90_000);
        // 同一段在 UTC 那天找不到。
        assert!(log.read(LocalDay(20_261_214)).unwrap().0.is_empty());
    }

    #[test]
    fn midnight_rollover_opens_new_file() {
        let dir = temp_dir("rollover");
        let mut log = UsageLog::open(&dir.0).unwrap();
        // 北京时间 12-15 23:59 与 12-16 00:01。
        let late = BEIJING_MIDNIGHT + 23 * 3_600_000 + 29 * 60_000;
        log.append(&span("a", Category::Work, late, 1000, ""), 8 * 3600)
            .unwrap();
        log.append(
            &span("b", Category::Work, late + 2 * 60_000, 1000, ""),
            8 * 3600,
        )
        .unwrap();
        assert_eq!(log.read(LocalDay(20_261_215)).unwrap().0.len(), 1);
        assert_eq!(log.read(LocalDay(20_261_216)).unwrap().0.len(), 1);
    }

    #[test]
    fn bad_lines_are_skipped() {
        let dir = temp_dir("badlines");
        let mut log = UsageLog::open(&dir.0).unwrap();
        log.append(
            &span("a", Category::Work, BEIJING_MIDNIGHT, 1000, ""),
            8 * 3600,
        )
        .unwrap();
        let mut file = OpenOptions::new()
            .append(true)
            .open(log.file_for(LocalDay(20_261_215)))
            .unwrap();
        file
            .write_all("not json\n{\"t\":1,\"ms\":1,\"app\":\"x\",\"cat\":\"不存在的类目\",\"title\":\"\"}\n\n".as_bytes())
            .unwrap();
        drop(file);
        let (spans, bad) = log.read(LocalDay(20_261_215)).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(bad, 2);
    }

    #[test]
    fn prune_only_old_well_named_files() {
        let dir = temp_dir("prune");
        let log = UsageLog::open(&dir.0).unwrap();
        for name in [
            "usage-2026-12-01.jsonl",
            "usage-2026-12-10.jsonl",
            "usage-2026-12-15.jsonl",
            "notes.txt",
            "usage-x.jsonl",
            "usage-1.jsonl",
        ] {
            std::fs::write(dir.0.join(name), b"").unwrap();
        }
        assert_eq!(log.prune_before(LocalDay(20_261_210)).unwrap(), 1);
        assert!(dir.0.join("usage-2026-12-10.jsonl").exists());
        assert!(dir.0.join("notes.txt").exists());
        assert!(dir.0.join("usage-x.jsonl").exists());
        assert!(dir.0.join("usage-1.jsonl").exists());
        assert!(!dir.0.join("usage-2026-12-01.jsonl").exists());
    }

    #[test]
    fn day_parsing() {
        assert_eq!(
            parse_day("usage-2026-12-15.jsonl"),
            Some(LocalDay(20_261_215))
        );
        assert_eq!(parse_day("usage-2026-12-15.json"), None);
        assert_eq!(parse_day("xusage-2026-12-15.jsonl"), None);
        assert_eq!(parse_day("usage-nope.jsonl"), None);
        assert_eq!(parse_day("usage-1.jsonl"), None);
        assert_eq!(parse_day("usage-+1234567.jsonl"), None);
        assert_eq!(parse_day("usage-20261215.jsonl"), None);
    }
}
