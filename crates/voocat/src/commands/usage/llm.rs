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
mod tests;
