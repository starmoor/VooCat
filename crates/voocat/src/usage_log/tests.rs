//! 使用记录落盘、跨午夜滚动、坏行容错、旧文件清理与文件名日期解析测试。

use super::*;

/// 测试用的临时目录，离开作用域就删，断言失败也不留垃圾。
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(tag: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("voocat-usage-test-{tag}-{}", std::process::id()));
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
    file.write_all(
        "not json\n{\"t\":1,\"ms\":1,\"app\":\"x\",\"cat\":\"不存在的类目\",\"title\":\"\"}\n\n"
            .as_bytes(),
    )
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
