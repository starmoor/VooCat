//! 大模型发言请求与响应的日志格式化与凭据脱敏辅助。
//! 子模块导航：凭据脱敏与截断 `redact`、脱敏单元测试 `tests`。

mod redact;

use std::fmt::Write;

use whisker_core::{logging::LogLevel, mind::Reason};
use whisker_llm::{ChatOutcome, client::LlmError};

use super::{Ask, clean_speech};

pub(super) use redact::{sanitize, sanitize_plain};

pub(super) const LOG_CAP: usize = 128;
pub(super) const ERR_CAP: usize = 160;
const REQ_CAP: usize = 160;
const RESP_CAP: usize = 200;
const MODEL_CAP: usize = 80;

/// 待同步到运行日志与调试窗日志区的单条大模型记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct BrainLog {
    pub(in crate::runtime) level: LogLevel,
    pub(in crate::runtime) message: String,
}

pub(super) fn sanitize_model(raw: &str, secret: &str) -> String {
    let cleaned = sanitize_plain(raw, secret, MODEL_CAP);
    if cleaned.is_empty() {
        "-".to_string()
    } else {
        cleaned
    }
}

pub(super) fn format_req(id: u64, model: &str, ask: &Ask, secret: &str) -> BrainLog {
    let message = match ask {
        Ask::Chat { text } => {
            let msg = sanitize(text, secret, REQ_CAP);
            format!("#{id} req chat model={model} msg=\"{msg}\"")
        }
        Ask::React {
            reason, fallback, ..
        } => {
            let tag = reason_tag(reason);
            let fb = sanitize(fallback, secret, REQ_CAP);
            format!("#{id} req react({tag}) model={model} fallback=\"{fb}\"")
        }
    };
    BrainLog {
        level: LogLevel::Info,
        message,
    }
}

pub(super) fn format_resp(
    id: u64,
    model: &str,
    ask: &Ask,
    elapsed_ms: u128,
    result: &Result<ChatOutcome, LlmError>,
    secret: &str,
) -> BrainLog {
    let kind = ask_kind(ask);
    match result {
        Ok(res) => {
            let cleaned = clean_speech(&res.content);
            let status = if !cleaned.is_empty() {
                "ok"
            } else if !res.tool_calls.is_empty() {
                "tool_only"
            } else {
                "empty"
            };
            let fin = sanitize_plain(&res.finish_reason, secret, 32);
            let fin = if fin.is_empty() { "-" } else { fin.as_str() };
            let mut message = format!(
                "#{id} resp {kind} model={model} {elapsed_ms}ms status={status} finish={fin}"
            );
            if status == "empty" {
                let _ = write!(message, " raw_chars={}", res.content.chars().count());
            }
            if !res.tool_calls.is_empty() {
                let names: Vec<_> = res
                    .tool_calls
                    .iter()
                    .map(|c| sanitize_plain(&c.function.name, secret, 64))
                    .collect();
                let _ = write!(message, " tools=[{}]", names.join(","));
            }
            let reasoning_chars = res.reasoning.chars().count();
            if reasoning_chars > 0 {
                let _ = write!(message, " reasoning_chars={reasoning_chars}");
            }
            if !cleaned.is_empty() {
                let text = sanitize(&cleaned, secret, RESP_CAP);
                let _ = write!(message, " text=\"{text}\"");
            }
            BrainLog {
                level: if status == "empty" && matches!(ask, Ask::Chat { .. }) {
                    LogLevel::Warn
                } else {
                    LogLevel::Info
                },
                message,
            }
        }
        Err(e) => {
            let code = match e {
                LlmError::Transport(_) => "transport".to_string(),
                LlmError::Status(s, _) => s.to_string(),
                LlmError::Invalid(_) => "invalid".to_string(),
                LlmError::Stream(_) => "stream".to_string(),
            };
            let err = sanitize(&e.to_string(), secret, ERR_CAP);
            BrainLog {
                level: LogLevel::Warn,
                message: format!(
                    "#{id} resp {kind} model={model} {elapsed_ms}ms status=err({code}) err=\"{err}\""
                ),
            }
        }
    }
}

fn ask_kind(ask: &Ask) -> String {
    match ask {
        Ask::Chat { .. } => "chat".to_string(),
        Ask::React { reason, .. } => format!("react({})", reason_tag(reason)),
    }
}

fn reason_tag(reason: &Reason) -> &'static str {
    match reason {
        Reason::Returned { .. } => "returned",
        Reason::WorkStreak { .. } => "work_streak",
        Reason::Resumed { .. } => "resumed",
        Reason::Water => "water",
        Reason::Morning => "morning",
        Reason::Reminder { .. } => "reminder",
        Reason::Hungry => "hungry",
        Reason::Thirsty => "thirsty",
        Reason::Petted { .. } => "petted",
        Reason::Flavor(_) => "flavor",
    }
}

#[cfg(test)]
mod tests;
