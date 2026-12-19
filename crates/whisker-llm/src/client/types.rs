//! HTTP 客户端公共类型：流式增量事件、对话结果与调用错误分类。

use serde_json::Value;

use super::redact_error_text;

/// 回调收到的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    Text(String),
    Reasoning(String),
    /// 一个工具调用凑齐了，可以马上去执行。
    Tool(crate::message::ToolCall),
}

/// 一次对话的结果。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ChatOutcome {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<crate::message::ToolCall>,
    pub finish_reason: String,
    /// 模型自己报的用量，不一定有。
    pub usage: Option<Value>,
}

impl ChatOutcome {
    /// 将原始 `usage` JSON 提取为结构化 token 用量。
    pub fn token_usage(&self) -> Option<crate::TokenUsage> {
        self.usage.as_ref().and_then(crate::TokenUsage::from_value)
    }
}

/// 调用失败的分类，调用方据此决定重试还是放弃。
#[derive(Debug, PartialEq, Eq)]
pub enum LlmError {
    /// 网络层：连不上、超时、断流。
    Transport(String),
    /// 服务端返回了非 2xx。第一项是状态码，第二项是尽量读出来的错误正文。
    Status(u16, String),
    /// 请求本身写错了，比如地址缺协议。
    Invalid(String),
    /// 状态码是 200，但流里没有可用内容：服务端把错误包在流里，或者一句回复都没有。
    Stream(String),
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LlmError::Transport(message) => write!(f, "网络问题：{message}"),
            LlmError::Status(code, body) => write!(f, "服务端返回 {code}：{body}"),
            LlmError::Invalid(message) => write!(f, "请求无效：{message}"),
            LlmError::Stream(message) => write!(f, "流里没有可用内容：{message}"),
        }
    }
}

impl LlmError {
    /// 把消息里出现的 key 与 URL `userinfo@` 换掉。服务端的错误正文是它收到什么就回什么，
    /// 而这些消息要进日志与终端。
    pub(super) fn redacted(self, key: &str) -> LlmError {
        match self {
            LlmError::Transport(message) => LlmError::Transport(redact_error_text(&message, key)),
            LlmError::Status(code, body) => LlmError::Status(code, redact_error_text(&body, key)),
            LlmError::Invalid(message) => LlmError::Invalid(redact_error_text(&message, key)),
            LlmError::Stream(message) => LlmError::Stream(redact_error_text(&message, key)),
        }
    }
}

impl From<ureq::Error> for LlmError {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(code) => LlmError::Status(code, String::new()),
            other => LlmError::Transport(other.to_string()),
        }
    }
}
