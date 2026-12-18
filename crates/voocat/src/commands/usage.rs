//! usage：读某一天（或最近多天）的使用记录并汇总，支持 `--summary` 产出脱敏猫味回顾小结，以及 `--tokens` 查看四项独立的 token 用量统计。默认今天，无记录按零算，不报错。
//! 子模块导航：日期解析与窗口读取 `date`、使用回顾大模型润色 `llm`。

use std::{io, path::Path};

use serde_json::{Value, json};
use whisker_core::{
    paths::AppDirs,
    time::{LocalDay, UnixMs, local_parts},
};

use crate::{
    cli::Opts,
    commands::default_platform,
    runtime::token_usage::{self, TokenUsageSummary, UsageBucket, UsageTotals},
    usage_log::UsageLog,
    usage_summary,
};

mod date;
mod llm;
#[cfg(test)]
use date::prev_day;
use date::{human, parse_day, parse_days, read_span_window};
#[cfg(test)]
use whisker_core::perceive::FocusSpan;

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

#[cfg(test)]
mod tests;
