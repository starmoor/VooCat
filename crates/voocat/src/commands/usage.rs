//! usage：读某一天（或最近多天）的使用记录并汇总，支持 `--summary` 产出脱敏猫味回顾小结，以及 `--tokens` 查看四项独立的 token 用量统计。默认今天，无记录按零算，不报错。

use std::{io, path::Path};

use serde_json::{Value, json};
use whisker_core::{
    paths::AppDirs,
    perceive::FocusSpan,
    time::{LocalDay, UnixMs, local_parts},
};

use crate::{
    cli::Opts,
    commands::default_platform,
    runtime::token_usage::{self, TokenUsageSummary, UsageBucket, UsageTotals},
    usage_log::UsageLog,
    usage_summary,
};

mod llm;

const MAX_SUMMARY_DAYS: u32 = 31;

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    check_usage_opts(opts)?;
    if opts.has("tokens") {
        let explicit_day = opts
            .get("day")
            .or_else(|| opts.get("date"))
            .map(parse_day)
            .transpose()?;
        let dirs = AppDirs::detect()?;
        let today = explicit_day.unwrap_or_else(|| now_local().0);
        println!(
            "{}",
            render_tokens_from(&token_usage::path(&dirs), opts, json, today)?
        );
        return Ok(0);
    }
    let dirs = AppDirs::detect()?;
    let log = UsageLog::open(dirs.shared_dir().join("usage"))?;
    let (today, offset_secs) = now_local();
    let output = render_with(&log, opts, json, today, offset_secs, |recap| {
        llm::polish_for_dirs(&dirs, recap, today)
    })?;
    println!("{output}");
    Ok(0)
}

fn now_local() -> (LocalDay, i32) {
    let platform = default_platform();
    let now = UnixMs(crate::crash::unix_ms_now());
    let offset_secs = platform.local_offset_secs(now);
    (local_parts(now, offset_secs).0, offset_secs)
}

#[cfg(test)]
fn render(
    log: &UsageLog,
    opts: &Opts,
    json: bool,
    today: LocalDay,
    offset_secs: i32,
) -> io::Result<String> {
    render_with(log, opts, json, today, offset_secs, |_| {
        llm::PolishMeta::rule("未启用")
    })
}

fn render_with(
    log: &UsageLog,
    opts: &Opts,
    json: bool,
    today: LocalDay,
    offset_secs: i32,
    polish: impl FnOnce(&mut usage_summary::DailyRecap) -> llm::PolishMeta,
) -> io::Result<String> {
    check_usage_opts(opts)?;
    let day = resolve_day(opts, today)?;

    if opts.has("summary") {
        let days = parse_days(opts)?;
        let (spans, bad, label) = read_span_window(log, day, days)?;
        let mut recap = if days == 1 {
            usage_summary::summarize_day(day, &spans, offset_secs)
        } else {
            usage_summary::summarize_with_label(label, &spans, offset_secs)
        };
        let llm_meta = opts.has("llm").then(|| polish(&mut recap));
        if json {
            let mut value = serde_json::to_value(&recap)
                .map_err(|e| io::Error::other(format!("序列化使用回顾失败：{e}")))?;
            if let Some(obj) = value.as_object_mut() {
                obj.insert("ok".into(), json!(true));
                obj.insert("bad_lines".into(), json!(bad));
                if let Some(meta) = llm_meta {
                    obj.insert("source".into(), json!(meta.source));
                    if let Some(reason) = meta.fallback_reason {
                        obj.insert("fallback_reason".into(), json!(reason));
                    }
                }
            }
            return Ok(value.to_string());
        }
        return Ok(usage_summary::format_recap_text(&recap));
    }

    let (spans, bad) = log.read(day)?;
    let summary = whisker_core::usage::summarize(&spans);
    if json {
        let by_category: Vec<_> = summary
            .by_category
            .iter()
            .map(|c| json!({"category": c.category.label(), "ms": c.ms}))
            .collect();
        let by_app: Vec<_> = summary
            .by_app
            .iter()
            .map(|a| json!({"app": a.app, "ms": a.ms}))
            .collect();
        Ok(json!({
            "ok": true,
            "day": day.dashed(),
            "focused_ms": summary.focused_ms,
            "work_ms": summary.work_ms,
            "spans": summary.spans,
            "bad_lines": bad,
            "by_category": by_category,
            "by_app": by_app,
        })
        .to_string())
    } else {
        let parts: Vec<String> = summary
            .by_category
            .iter()
            .map(|c| format!("{} {}", c.category.label(), human(c.ms)))
            .collect();
        let apps: Vec<String> = summary
            .by_app
            .iter()
            .take(6)
            .map(|a| format!("{} {}", a.app, human(a.ms)))
            .collect();
        Ok(format!(
            "{} 有记录 {}，其中工作 {}。按类目：{}。按软件：{}",
            day.dashed(),
            human(summary.focused_ms),
            human(summary.work_ms),
            if parts.is_empty() {
                "无".to_string()
            } else {
                parts.join("，")
            },
            if apps.is_empty() {
                "无".to_string()
            } else {
                apps.join("，")
            }
        ))
    }
}

fn check_usage_opts(opts: &Opts) -> io::Result<()> {
    if opts.has("tokens") {
        check_tokens_opts(opts)?;
    }
    if opts.has("llm") && !opts.has("summary") {
        return Err(crate::cli::usage("--llm 必须与 --summary 同时使用".into()));
    }
    Ok(())
}

fn check_tokens_opts(opts: &Opts) -> io::Result<()> {
    if opts.has("summary") || opts.get("days").is_some() || opts.has("llm") {
        return Err(crate::cli::usage(
            "--tokens 不能与 --summary、--days 或 --llm 同时使用".into(),
        ));
    }
    Ok(())
}

fn resolve_day(opts: &Opts, today: LocalDay) -> io::Result<LocalDay> {
    match opts.get("day").or_else(|| opts.get("date")) {
        Some(text) => parse_day(text),
        None => Ok(today),
    }
}

fn render_tokens_from(file: &Path, opts: &Opts, json: bool, today: LocalDay) -> io::Result<String> {
    check_tokens_opts(opts)?;
    let day = resolve_day(opts, today)?;
    let summary = token_usage::load_summary_from(file);
    Ok(format_tokens(&summary, day, json))
}

fn totals_json(t: UsageTotals) -> Value {
    json!({"requests": t.requests, "in": t.input_tokens, "out": t.output_tokens, "cache_read": t.cache_read_tokens, "cache_write": t.cache_write_tokens, "total_tokens": t.total_tokens()})
}

fn buckets_json(buckets: &[UsageBucket]) -> Vec<Value> {
    buckets
        .iter()
        .map(|b| {
            let mut v = totals_json(b.totals);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("key".into(), json!(b.key));
            }
            v
        })
        .collect()
}

fn format_totals_line(t: UsageTotals) -> String {
    let (req, tot) = (t.requests, t.total_tokens());
    format!(
        "{req} 次请求，in+out {tot}（in {} / out {} / cache_read {} / cache_write {}）",
        t.input_tokens, t.output_tokens, t.cache_read_tokens, t.cache_write_tokens
    )
}

fn format_buckets(buckets: &[UsageBucket]) -> String {
    if buckets.is_empty() {
        return "无".to_string();
    }
    buckets
        .iter()
        .map(|b| format!("{} {}", b.key, format_totals_line(b.totals)))
        .collect::<Vec<_>>()
        .join("；")
}

fn format_tokens(summary: &TokenUsageSummary, day: LocalDay, json: bool) -> String {
    let day_totals = summary.today(day);
    if json {
        return json!({
            "ok": true,
            "day": day.dashed(),
            "day_totals": totals_json(day_totals),
            "total": totals_json(summary.total),
            "by_provider": buckets_json(&summary.by_provider),
            "by_model": buckets_json(&summary.by_model),
        })
        .to_string();
    }
    format!(
        "当日（{}）：{}\n累计：{}\n按服务商：{}\n按模型：{}",
        day.dashed(),
        format_totals_line(day_totals),
        format_totals_line(summary.total),
        format_buckets(&summary.by_provider),
        format_buckets(&summary.by_model),
    )
}

fn parse_days(opts: &Opts) -> io::Result<u32> {
    let raw = opts
        .number::<u32>("days")
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?;
    match raw {
        None => Ok(1),
        Some(n) if (1..=MAX_SUMMARY_DAYS).contains(&n) => Ok(n),
        Some(n) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--days 超出范围（1..={MAX_SUMMARY_DAYS}）：{n}"),
        )),
    }
}

fn read_span_window(
    log: &UsageLog,
    end_day: LocalDay,
    days: u32,
) -> io::Result<(Vec<FocusSpan>, u32, String)> {
    let mut day_list = Vec::with_capacity(days as usize);
    let mut cur = end_day;
    for _ in 0..days {
        day_list.push(cur);
        cur = prev_day(cur);
    }
    day_list.reverse();
    let mut spans = Vec::new();
    let mut bad_total = 0u32;
    for &d in &day_list {
        let (day_spans, bad) = log.read(d)?;
        spans.extend(day_spans);
        bad_total = bad_total.saturating_add(bad);
    }
    let label = if days == 1 {
        end_day.dashed()
    } else {
        format!("{}..{}", day_list[0].dashed(), end_day.dashed())
    };
    Ok((spans, bad_total, label))
}

/// 推算前一公历日（支持跨月、跨年与闰年）。
fn prev_day(day: LocalDay) -> LocalDay {
    let mut y = day.0 / 10_000;
    let mut m = day.0 / 100 % 100;
    let mut d = day.0 % 100;
    if d > 1 {
        d -= 1;
    } else {
        if m > 1 {
            m -= 1;
        } else {
            y = y.saturating_sub(1);
            m = 12;
        }
        d = days_in_month(y, m);
    }
    LocalDay(y * 10_000 + m * 100 + d)
}

fn days_in_month(y: u32, m: u32) -> u32 {
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `2026-12-15` 或 `20261215` 都认，别的一律报用法错误。
fn parse_day(text: &str) -> io::Result<LocalDay> {
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--day 的值不对：{text}，应形如 2026-12-15"),
        )
    };
    // 只认这两种写法。原先把非数字滤掉再解析，2026-99-99 这种不存在的日子会悄悄读成“零记录”。
    let b = text.as_bytes();
    let parts: [&[u8]; 3] = match b.len() {
        10 if b[4] == b'-' && b[7] == b'-' => [&b[0..4], &b[5..7], &b[8..10]],
        8 => [&b[0..4], &b[4..6], &b[6..8]],
        _ => return Err(bad()),
    };
    let mut ymd = [0u32; 3];
    for (slot, part) in ymd.iter_mut().zip(parts) {
        *slot = part
            .iter()
            .try_fold(0u32, |acc, &c| {
                c.is_ascii_digit().then(|| acc * 10 + u32::from(c - b'0'))
            })
            .ok_or_else(bad)?;
    }
    let [y, m, d] = ymd;
    let month_days = days_in_month(y, m);
    let valid = (1900..=2999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month_days;
    valid
        .then_some(LocalDay(y * 10_000 + m * 100 + d))
        .ok_or_else(bad)
}

fn human(ms: u64) -> String {
    let minutes = ms / 60_000;
    if minutes < 60 {
        format!("{minutes} 分钟")
    } else {
        format!("{} 小时 {} 分钟", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use whisker_core::apps::Category;

    fn temp_usage_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("voocat_usage_cmd_{tag}_{}", std::process::id()));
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
}
