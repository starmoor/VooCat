//! 每日使用回顾小结与隐私脱敏单元测试。

use super::*;
use whisker_core::{time::UnixMs, world::MAX_SPEECH_CHARS};

// 2026-12-18 00:00:00 UTC+8 = 2026-12-17 16:00:00 UTC
const DAY_START_UTC_MS: u64 = 1_797_523_200_000;
const BEIJING_OFFSET: i32 = 8 * 3600;
const SAMPLE_DAY: LocalDay = LocalDay(20_261_218);

fn span_at(
    hour: u64,
    minute: u64,
    dur_mins: u64,
    category: Category,
    app: &str,
    title: &str,
) -> FocusSpan {
    let start = DAY_START_UTC_MS + hour * MS_PER_HOUR + minute * MS_PER_MINUTE;
    let end = start + dur_mins * MS_PER_MINUTE;
    FocusSpan {
        app: app.to_string(),
        category,
        title: title.to_string(),
        start: UnixMs(start),
        end: UnixMs(end),
    }
}

#[test]
fn empty_day_produces_quiet_cat_headline() {
    let recap = summarize_day(SAMPLE_DAY, &[], BEIJING_OFFSET);
    assert_eq!(recap.date, "2026-12-18");
    assert_eq!(recap.total_minutes, 0);
    assert_eq!(recap.top_category, None);
    assert!(recap.categories.is_empty());
    assert!(recap.headline.contains("打了个盹"));
    assert!(recap.headline.chars().count() <= MAX_SPEECH_CHARS);
}

#[test]
fn light_usage_day() {
    let spans = vec![span_at(10, 0, 20, Category::Browser, "Chrome", "news")];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    assert_eq!(recap.total_minutes, 20);
    assert_eq!(recap.top_category.as_deref(), Some("浏览网页"));
    assert!(recap.headline.contains("20 分钟"));
    assert!(recap.headline.chars().count() <= MAX_SPEECH_CHARS);
}

#[test]
fn heavy_work_and_streak_merging() {
    let spans = vec![
        span_at(9, 0, 70, Category::Work, "Code", "main.rs"),
        // 间隔 3 分钟，计入同一连续工作段。
        span_at(10, 13, 60, Category::Reading, "Chrome", "rust docs"),
        // 间隔 30 分钟，断开重新计段。
        span_at(11, 43, 130, Category::Work, "Code", "lib.rs"),
    ];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    assert_eq!(recap.work_minutes, 260);
    // 第一段 9:00..11:13 = 133 分钟，第二段 130 分钟。
    assert_eq!(recap.longest_work_streak_minutes, 133);
    assert!(recap.headline.contains("伸个懒腰"));
    assert!(recap.headline.chars().count() <= MAX_SPEECH_CHARS);
}

#[test]
fn leisure_dominant_day() {
    let spans = vec![
        span_at(14, 0, 30, Category::Work, "Code", "notes"),
        span_at(15, 0, 90, Category::Game, "Steam", "Hades"),
        span_at(17, 0, 45, Category::Media, "Spotify", "playlist"),
    ];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    assert_eq!(recap.leisure_minutes, 135);
    assert_eq!(recap.top_category.as_deref(), Some("玩游戏"));
    assert!(recap.headline.contains("玩游戏"));
    assert!(recap.headline.contains("惬意"));
    assert!(recap.headline.chars().count() <= MAX_SPEECH_CHARS);
}

#[test]
fn late_night_usage_detected_across_midnight_boundary() {
    let spans = vec![
        // 22:30 开始，持续 90 分钟：23:00–24:00 共 60 分钟属于深夜。
        span_at(22, 30, 90, Category::Work, "Code", "hotfix"),
        // 凌晨 00:15 持续 20 分钟：全部属于深夜。
        span_at(0, 15, 20, Category::Browser, "Chrome", "docs"),
    ];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    assert_eq!(recap.late_night_minutes, 80);
    assert!(recap.headline.contains("深夜"));
    assert!(recap.headline.contains("早点去睡"));
    assert!(recap.headline.chars().count() <= MAX_SPEECH_CHARS);
}

#[test]
fn equal_duration_tie_breaking_is_deterministic() {
    let spans = vec![
        span_at(10, 0, 60, Category::Media, "Bilibili", "video"),
        span_at(11, 0, 60, Category::Work, "Code", "app"),
        span_at(12, 0, 60, Category::Browser, "Chrome", "tabs"),
    ];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    let names: Vec<&str> = recap
        .categories
        .iter()
        .map(|c| c.category.as_str())
        .collect();
    assert_eq!(names, vec!["工作", "浏览网页", "看视频听歌"]);
    assert_eq!(recap.top_category.as_deref(), Some("工作"));
}

#[test]
fn extreme_durations_still_fit_speech_bubble() {
    let spans = vec![span_at(8, 0, 999_999, Category::Work, "Code", "marathon")];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    assert!(recap.headline.chars().count() <= MAX_SPEECH_CHARS);
}

#[test]
fn privacy_never_leaks_window_titles_or_executable_paths() {
    let secret_title = "机密财务报表-Q4-secret-9981.xlsx";
    let secret_app = r"C:\Users\Nate\Private\TopSecretApp.exe";
    let spans = vec![
        span_at(10, 0, 90, Category::Work, secret_app, secret_title),
        span_at(
            12,
            0,
            60,
            Category::Media,
            "/opt/secret/player",
            "private-video-123",
        ),
    ];
    let recap = summarize_day(SAMPLE_DAY, &spans, BEIJING_OFFSET);
    let json = serde_json::to_string(&recap).unwrap();
    let text = format_recap_text(&recap);
    let brief = llm_fact_brief(&recap);

    for output in [&recap.headline, &json, &text, &brief] {
        assert!(!output.contains(secret_title), "leaked title: {output}");
        assert!(!output.contains(secret_app), "leaked app path: {output}");
        assert!(
            !output.contains("TopSecretApp"),
            "leaked app name: {output}"
        );
        assert!(
            !output.contains("private-video-123"),
            "leaked media title: {output}"
        );
        assert!(
            !output.contains("/opt/secret"),
            "leaked unix path: {output}"
        );
    }
}

#[test]
fn focus_week_bar_covers_empty_peak_full_and_midnight_crossing() {
    // 1. 全零记录优雅降级为温和提示。
    let empty = build_focus_week_bar(&[], SAMPLE_DAY, BEIJING_OFFSET);
    assert_eq!(empty.active_days, 0);
    assert_eq!(empty.total_minutes, 0);
    assert_eq!(empty.daily_minutes, [0; 7]);
    assert!(empty.bar_text.contains("暂无记录"), "{}", empty.bar_text);

    // 2. 单日峰值（仅当天 120 分钟）。
    let single = vec![span_at(10, 0, 120, Category::Work, "Code", "focus")];
    let peak = build_focus_week_bar(&single, SAMPLE_DAY, BEIJING_OFFSET);
    assert_eq!(peak.active_days, 1);
    assert_eq!(peak.total_minutes, 120);
    assert_eq!(peak.daily_minutes[6], 120);
    assert!(peak.bar_text.contains('█'), "{}", peak.bar_text);
    assert!(peak.bar_text.contains("1天/120分"), "{}", peak.bar_text);

    // 3. 满勤 7 天（每天递增 30 分钟，含 2026-12-12..2026-12-18）。
    let full_spans: Vec<FocusSpan> = (0..7u64)
        .map(|i| {
            let start = DAY_START_UTC_MS - (6 - i) * MS_PER_DAY + 9 * MS_PER_HOUR;
            FocusSpan {
                app: "SecretApp.exe".into(),
                category: Category::Work,
                title: "绝密标题".into(),
                start: UnixMs(start),
                end: UnixMs(start + (i + 1) * 30 * MS_PER_MINUTE),
            }
        })
        .collect();
    let full = build_focus_week_bar(&full_spans, SAMPLE_DAY, BEIJING_OFFSET);
    assert_eq!(full.active_days, 7);
    assert_eq!(full.total_minutes, 840);
    assert_eq!(full.daily_minutes, [30, 60, 90, 120, 150, 180, 210]);
    assert!(full.bar_text.contains("7天/840分"), "{}", full.bar_text);
    assert!(!full.bar_text.contains("SecretApp"));
    assert!(!full.bar_text.contains("绝密标题"));

    // 4. 跨午夜边界：2026-12-17 23:30 开始持续 90 分钟 → 30 分钟归前一天，60 分钟归当天。
    let cross_start = DAY_START_UTC_MS - 30 * MS_PER_MINUTE;
    let cross = vec![FocusSpan {
        app: "Code".into(),
        category: Category::Work,
        title: "night".into(),
        start: UnixMs(cross_start),
        end: UnixMs(cross_start + 90 * MS_PER_MINUTE),
    }];
    let cross_bar = build_focus_week_bar(&cross, SAMPLE_DAY, BEIJING_OFFSET);
    assert_eq!(cross_bar.active_days, 2);
    assert_eq!(cross_bar.daily_minutes[5], 30);
    assert_eq!(cross_bar.daily_minutes[6], 60);
    assert_eq!(cross_bar.total_minutes, 90);
}
