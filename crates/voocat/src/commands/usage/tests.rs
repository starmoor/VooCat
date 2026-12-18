//! 命令行 `usage` 子命令单元测试（日期校验、汇总回顾与 `--tokens` 统计输出）。

use super::*;
use std::path::PathBuf;
use whisker_core::apps::Category;

fn temp_usage_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voocat_usage_cmd_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn day_must_be_a_real_date() {
    assert_eq!(parse_day("2026-12-15").unwrap(), LocalDay(20_261_215));
    assert_eq!(parse_day("20261215").unwrap(), LocalDay(20_261_215));
    assert_eq!(parse_day("20240229").unwrap(), LocalDay(20_240_229));
    // 不存在的日子、缺位、混进别的字符，都报用法错误，不悄悄读成零记录。
    for bad in [
        "2026-99-99",
        "2026-02-29",
        "2026-02-30",
        "2026-13-01",
        "2026-00-10",
        "2026-12-00",
        "2026-12",
        "2026121",
        "2026/12/15",
        " 2026-12-15",
        "x20261215",
        "today",
    ] {
        assert!(
            parse_day(bad).unwrap_err().kind() == io::ErrorKind::InvalidInput,
            "{bad}"
        );
    }
}

#[test]
fn prev_day_handles_month_year_and_leap_boundaries() {
    assert_eq!(prev_day(LocalDay(20_260_101)), LocalDay(20_251_231));
    assert_eq!(prev_day(LocalDay(20_240_301)), LocalDay(20_240_229));
    assert_eq!(prev_day(LocalDay(20_260_301)), LocalDay(20_260_228));
}

#[test]
fn summary_flag_outputs_text_and_sanitized_json() {
    let dir = temp_usage_dir("summary");
    let mut log = UsageLog::open(dir.clone()).unwrap();
    let day = LocalDay(20_261_218);
    let offset = 8 * 3600;
    // 2026-12-18 10:00 UTC+8 = 2026-12-18 02:00 UTC
    let start = 1_797_523_200_000 + 10 * 3_600_000;
    let span = FocusSpan {
        app: r"C:\Secret\InternalApp.exe".into(),
        category: Category::Work,
        title: "绝密工资表.xlsx".into(),
        start: UnixMs(start),
        end: UnixMs(start + 90 * 60_000),
    };
    log.append(&span, offset).unwrap();

    let opts = Opts::parse(
        &["--summary", "--date", "2026-12-18"],
        &["day", "date", "days"],
        &["summary"],
    )
    .unwrap();

    let text = render(&log, &opts, false, day, offset).unwrap();
    assert!(text.contains("2026-12-18 小结："));
    assert!(text.contains("工作"));
    assert!(!text.contains("InternalApp"));
    assert!(!text.contains("绝密工资表"));

    let json_out = render(&log, &opts, true, day, offset).unwrap();
    let val: serde_json::Value = serde_json::from_str(&json_out).unwrap();
    assert_eq!(val["ok"], true);
    assert_eq!(val["date"], "2026-12-18");
    assert_eq!(val["total_minutes"], 90);
    assert_eq!(val["work_minutes"], 90);
    assert_eq!(val["top_category"], "工作");
    assert!(!json_out.contains("InternalApp"));
    assert!(!json_out.contains("绝密工资表"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn summary_days_window_aggregates_multiple_days() {
    let dir = temp_usage_dir("days");
    let mut log = UsageLog::open(dir.clone()).unwrap();
    let day2 = LocalDay(20_261_218);
    let offset = 8 * 3600;
    let base = 1_797_523_200_000;
    log.append(
        &FocusSpan {
            app: "Steam".into(),
            category: Category::Game,
            title: "GameA".into(),
            start: UnixMs(base - 10 * 3_600_000),
            end: UnixMs(base - 9 * 3_600_000),
        },
        offset,
    )
    .unwrap();
    log.append(
        &FocusSpan {
            app: "Code".into(),
            category: Category::Work,
            title: "main.rs".into(),
            start: UnixMs(base + 10 * 3_600_000),
            end: UnixMs(base + 12 * 3_600_000),
        },
        offset,
    )
    .unwrap();

    let opts = Opts::parse(
        &["--summary", "--day", "2026-12-18", "--days", "2"],
        &["day", "date", "days"],
        &["summary"],
    )
    .unwrap();
    let json_out = render(&log, &opts, true, day2, offset).unwrap();
    let val: serde_json::Value = serde_json::from_str(&json_out).unwrap();
    assert_eq!(val["date"], "2026-12-17..2026-12-18");
    assert_eq!(val["total_minutes"], 180);
    assert_eq!(val["work_minutes"], 120);
    assert_eq!(val["leisure_minutes"], 60);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tokens_mode_handles_empty_multi_day_four_fields_json_and_conflicts() {
    use whisker_llm::TokenUsage;

    let dir = temp_usage_dir("tokens");
    let file = dir.join("token-usage.json");
    let day1 = LocalDay(20_261_217);
    let day2 = LocalDay(20_261_218);
    let parse =
        |a: &[&str]| Opts::parse(a, &["day", "date", "days"], &["summary", "tokens"]).unwrap();
    let render_json = |o: &Opts, d| -> Value {
        serde_json::from_str(&render_tokens_from(&file, o, true, d).unwrap()).unwrap()
    };
    let add = |d, p, m, i, o, cr, cw| {
        let u = TokenUsage {
            input_tokens: i,
            output_tokens: o,
            cache_read_tokens: cr,
            cache_write_tokens: cw,
        };
        token_usage::record_at(&file, d, p, m, u).unwrap();
    };

    // 无记录时文本与 JSON 均友好归零、不报错。
    let opts_empty = parse(&["--tokens"]);
    let empty_text = render_tokens_from(&file, &opts_empty, false, day2).unwrap();
    for s in [
        "当日（2026-12-18）：0 次请求，in+out 0（in 0 / out 0 / cache_read 0 / cache_write 0）",
        "按服务商：无",
        "按模型：无",
    ] {
        assert!(empty_text.contains(s), "{empty_text}");
    }
    let zero = json!({"requests": 0, "in": 0, "out": 0, "cache_read": 0, "cache_write": 0, "total_tokens": 0});
    let ev = render_json(&opts_empty, day2);
    assert_eq!(
        ev,
        json!({"ok": true, "day": "2026-12-18", "day_totals": zero, "total": zero, "by_provider": [], "by_model": []})
    );

    // 写入多日、多服务商、四项均非零的独立计数。
    add(day1, "deepseek", "deepseek-chat", 300, 80, 40, 10);
    add(day2, "deepseek", "deepseek-chat", 100, 20, 60, 15);
    add(day2, "glm", "glm-4.5", 50, 30, 5, 7);

    let opts_day2 = parse(&["--tokens", "--date", "2026-12-18"]);
    let text = render_tokens_from(&file, &opts_day2, false, day1).unwrap();
    for s in [
        "当日（2026-12-18）：2 次请求，in+out 200（in 150 / out 50 / cache_read 65 / cache_write 22）",
        "累计：3 次请求，in+out 580（in 450 / out 130 / cache_read 105 / cache_write 32）",
        "deepseek 2 次请求，in+out 500（in 400 / out 100 / cache_read 100 / cache_write 25）",
        "glm 1 次请求，in+out 80（in 50 / out 30 / cache_read 5 / cache_write 7）",
        "deepseek-chat 2 次请求",
        "glm-4.5 1 次请求",
    ] {
        assert!(text.contains(s), "missing {s} in:\n{text}");
    }
    let val = render_json(&opts_day2, day1);
    assert_eq!(val["ok"], true);
    assert_eq!(val["day"], "2026-12-18");
    assert_eq!(
        val["day_totals"],
        json!({"requests": 2, "in": 150, "out": 50, "cache_read": 65, "cache_write": 22, "total_tokens": 200})
    );
    assert_eq!(
        val["total"],
        json!({"requests": 3, "in": 450, "out": 130, "cache_read": 105, "cache_write": 32, "total_tokens": 580})
    );
    assert_eq!(
        (
            val["by_provider"][0]["key"].as_str(),
            val["by_provider"][0]["total_tokens"].as_u64(),
            val["by_provider"][1]["key"].as_str()
        ),
        (Some("deepseek"), Some(500), Some("glm"))
    );
    assert_eq!(
        (
            val["by_model"][0]["key"].as_str(),
            val["by_model"][1]["key"].as_str()
        ),
        (Some("deepseek-chat"), Some("glm-4.5"))
    );

    // 与 --summary、--days 互斥，返回 InvalidInput（退出码 2）。
    for bad in [
        &["--tokens", "--summary"][..],
        &["--tokens", "--days", "3"][..],
        &["--tokens", "--summary", "--days", "3"][..],
    ] {
        let err = render_tokens_from(&file, &parse(bad), false, day2).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}: {err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
