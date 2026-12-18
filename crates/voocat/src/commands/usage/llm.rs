//! 每日使用回顾的大模型口吻润色与脱敏回退：仅发送 `usage_summary::llm_fact_brief`，无模型或失败时回退规则模板。

use std::{io, time::Duration};

use whisker_core::{paths::AppDirs, time::LocalDay, world::fit_speech};
use whisker_llm::{
    Provider, TokenUsage,
    client::{ChatOutcome, Client, LlmError},
    message::Message,
};

use crate::{
    llm_config::{self, Choice},
    runtime::token_usage,
    usage_summary::{self, DailyRecap},
};

const LLM_READ_TIMEOUT: Duration = Duration::from_secs(20);
const SYSTEM_PROMPT: &str = "你是一只住在主人电脑桌面上的橘猫。请根据给定的脱敏使用统计，用简短、自然、克制的猫口吻润色成一句话回顾，不要编造未出现的软件或细节，不要加引号、动作描写或列表。";

/// `--summary --llm` 润色结果来源与脱敏回退原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PolishMeta {
    pub source: &'static str,
    pub fallback_reason: Option<String>,
}

impl PolishMeta {
    pub(super) fn llm() -> Self {
        Self {
            source: "llm",
            fallback_reason: None,
        }
    }

    pub(super) fn rule(reason: impl Into<String>) -> Self {
        Self {
            source: "rule",
            fallback_reason: Some(reason.into()),
        }
    }
}

/// 读取本机大模型配置并尝试润色 `recap.headline`；失败时保留规则模板并返回脱敏原因。
pub(super) fn polish_for_dirs(
    dirs: &AppDirs,
    recap: &mut DailyRecap,
    today: LocalDay,
) -> PolishMeta {
    polish_with(
        recap,
        || llm_config::choose(dirs),
        |provider, messages| {
            let client = Client::new(LLM_READ_TIMEOUT)?;
            client.chat(provider, messages, &[], |_| true)
        },
        |provider, model, usage| {
            let _ = token_usage::record(dirs, today, provider, model, usage);
        },
    )
}

/// 可注入依赖的纯函数润色入口，便于离线单测（不触碰磁盘配置或网络）。
pub(super) fn polish_with<FChoose, FChat, FRecord>(
    recap: &mut DailyRecap,
    choose: FChoose,
    chat: FChat,
    mut record_usage: FRecord,
) -> PolishMeta
where
    FChoose: FnOnce() -> io::Result<Choice>,
    FChat: FnOnce(&Provider, &[Message]) -> Result<ChatOutcome, LlmError>,
    FRecord: FnMut(&str, &str, TokenUsage),
{
    if recap.total_minutes == 0 {
        return PolishMeta::rule("无有效使用记录，已跳过大模型润色");
    }
    let llm = match choose() {
        Ok(Choice::Ready(llm)) => llm,
        Ok(Choice::Missing) => return PolishMeta::rule("未配置大模型"),
        Ok(Choice::Disabled) => return PolishMeta::rule("大模型已禁用"),
        Err(_) => return PolishMeta::rule("大模型配置读取失败"),
    };
    let brief = usage_summary::llm_fact_brief(recap);
    let messages = [Message::system(SYSTEM_PROMPT), Message::user(brief)];
    let outcome = match chat(&llm.provider, &messages) {
        Ok(outcome) => outcome,
        Err(err) => return PolishMeta::rule(describe_llm_error(&err)),
    };
    if let Some(usage) = outcome.token_usage() {
        record_usage(&llm.provider.name, &llm.provider.model, usage);
    }
    let trimmed = outcome.content.trim();
    if trimmed.is_empty() {
        return PolishMeta::rule("大模型返回空内容");
    }
    recap.headline = fit_speech(trimmed);
    PolishMeta::llm()
}

/// 将 `LlmError` 映射为固定脱敏文案，绝不透出 API key、URL 或本地路径。
fn describe_llm_error(err: &LlmError) -> String {
    match err {
        LlmError::Transport(_) => "网络请求失败或超时".to_string(),
        LlmError::Status(code, _) => format!("接口返回 HTTP {code}"),
        LlmError::Invalid(_) => "请求参数无效".to_string(),
        LlmError::Stream(_) => "响应流无可用内容".to_string(),
    }
}

#[cfg(test)]
mod tests {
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
}
