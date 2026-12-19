//! 每日使用回顾大模型润色、脱敏回退与参数校验单元测试。

use serde_json::{Value, json};
use whisker_core::{apps::Category, perceive::FocusSpan, time::UnixMs};

use super::*;
use crate::{cli::Opts, llm_config::Llm, usage_log::UsageLog};

fn sample_llm() -> Llm {
    let mut provider = Provider::preset("deepseek", "sk-secret-do-not-leak-999").unwrap();
    provider.model = "deepseek-chat".into();
    Llm {
        provider,
        source: "/Users/alice/.config/voocat/llm.toml".into(),
    }
}

fn sample_recap(minutes: u64) -> DailyRecap {
    let day = LocalDay(20_261_218);
    let offset = 8 * 3600;
    if minutes == 0 {
        return usage_summary::summarize_day(day, &[], offset);
    }
    let start = 1_797_523_200_000 + 9 * 3_600_000;
    let span = FocusSpan {
        app: r"C:\Users\secret\SalaryTool.exe".into(),
        category: Category::Work,
        title: "绝密工资明细-张三.xlsx".into(),
        start: UnixMs(start),
        end: UnixMs(start + minutes * 60_000),
    };
    usage_summary::summarize_day(day, &[span], offset)
}

#[test]
fn polishes_with_sanitized_brief_truncates_and_records_usage() {
    let mut recap = sample_recap(90);
    let expected_brief = usage_summary::llm_fact_brief(&recap);
    let long_reply = format!("  {}  ", "喵".repeat(80));
    let mut recorded = Vec::new();
    let meta = polish_with(
        &mut recap,
        || Ok(Choice::Ready(sample_llm())),
        |_, msgs| {
            assert_eq!(msgs.len(), 2);
            assert_eq!(msgs[1].content, expected_brief);
            for secret in ["SalaryTool", "绝密工资明细", "张三", "C:\\Users"] {
                assert!(!msgs[1].content.contains(secret), "{}", msgs[1].content);
            }
            Ok(ChatOutcome {
                content: long_reply.clone(),
                usage: Some(json!({"prompt_tokens": 120, "completion_tokens": 25})),
                ..ChatOutcome::default()
            })
        },
        |p, m, u| recorded.push((p.to_string(), m.to_string(), u)),
    );
    assert_eq!(meta, PolishMeta::llm());
    assert_eq!(recap.headline, fit_speech(long_reply.trim()));
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].0, "deepseek");
    assert_eq!(recorded[0].1, "deepseek-chat");
    assert_eq!(recorded[0].2.input_tokens, 120);
    assert_eq!(recorded[0].2.output_tokens, 25);
}

#[test]
fn skips_when_zero_minutes_and_falls_back_on_missing_disabled_errors_or_blank() {
    let mut empty = sample_recap(0);
    let orig_empty = empty.headline.clone();
    let meta = polish_with(
        &mut empty,
        || panic!("空记录不应读取配置"),
        |_, _| panic!("空记录不应调用模型"),
        |_, _, _| panic!("空记录不应记 token"),
    );
    assert_eq!(meta.source, "rule");
    assert_eq!(empty.headline, orig_empty);

    let check_fallback =
        |choice: io::Result<Choice>, resp: Result<ChatOutcome, LlmError>| -> String {
            let mut recap = sample_recap(60);
            let orig = recap.headline.clone();
            let mut resp = Some(resp);
            let meta = polish_with(
                &mut recap,
                || choice,
                |_, _| resp.take().unwrap(),
                |_, _, _| {},
            );
            assert_eq!(meta.source, "rule");
            assert_eq!(recap.headline, orig);
            let reason = meta.fallback_reason.expect("回退应附原因");
            for secret in ["sk-secret", "/Users/alice", "llm.toml"] {
                assert!(!reason.contains(secret), "回退原因泄漏敏感信息：{reason}");
            }
            reason
        };

    assert!(check_fallback(Ok(Choice::Missing), Ok(ChatOutcome::default())).contains("未配置"));
    assert!(check_fallback(Ok(Choice::Disabled), Ok(ChatOutcome::default())).contains("禁用"));
    assert!(
        check_fallback(
            Err(io::Error::other("读取 /Users/alice/llm.toml 失败")),
            Ok(ChatOutcome::default()),
        )
        .contains("配置")
    );
    assert!(
        check_fallback(
            Ok(Choice::Ready(sample_llm())),
            Err(LlmError::Status(503, "sk-secret-do-not-leak-999".into())),
        )
        .contains("503")
    );
    assert!(
        check_fallback(
            Ok(Choice::Ready(sample_llm())),
            Err(LlmError::Transport("timeout sk-secret".into())),
        )
        .contains("网络")
    );
    assert!(
        check_fallback(
            Ok(Choice::Ready(sample_llm())),
            Ok(ChatOutcome {
                content: "  \n\t ".into(),
                ..ChatOutcome::default()
            }),
        )
        .contains("空内容")
    );
}

#[test]
fn usage_llm_option_validation_and_json_source_fields() {
    let parse = |args: &[&str]| {
        Opts::parse(
            args,
            &["day", "date", "days"],
            &["summary", "tokens", "llm"],
        )
        .unwrap()
    };
    for bad in [
        &["--llm"][..],
        &["--tokens", "--llm"][..],
        &["--tokens", "--summary", "--llm"][..],
    ] {
        let err = super::super::check_usage_opts(&parse(bad)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}: {err}");
    }

    let dir = std::env::temp_dir().join(format!("voocat_usage_llm_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let log = UsageLog::open(dir.clone()).unwrap();
    let day = LocalDay(20_261_218);

    // 未传 --llm 时不附加 source / fallback_reason。
    let plain: Value = serde_json::from_str(
        &super::super::render_with(&log, &parse(&["--summary"]), true, day, 0, |_| {
            panic!("未传 --llm 不应调用润色")
        })
        .unwrap(),
    )
    .unwrap();
    assert!(plain.get("source").is_none());
    assert!(plain.get("fallback_reason").is_none());

    // 传 --llm 时附加 source（回退时附 fallback_reason）。
    let ruled: Value = serde_json::from_str(
        &super::super::render_with(&log, &parse(&["--summary", "--llm"]), true, day, 0, |_| {
            PolishMeta::rule("未配置大模型")
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(ruled["source"], "rule");
    assert_eq!(ruled["fallback_reason"], "未配置大模型");

    let polished: Value = serde_json::from_str(
        &super::super::render_with(&log, &parse(&["--summary", "--llm"]), true, day, 0, |r| {
            r.headline = "今天也辛苦啦，喵。".into();
            PolishMeta::llm()
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(polished["source"], "llm");
    assert!(polished.get("fallback_reason").is_none());
    assert_eq!(polished["headline"], "今天也辛苦啦，喵。");

    let _ = std::fs::remove_dir_all(&dir);
}
