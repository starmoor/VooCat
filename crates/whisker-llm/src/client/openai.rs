//! OpenAI 兼容请求体构建、`stream_options` 回退策略、SSE 流读取与基础 HTTP 客户端配置。

use std::{io::BufRead, time::Duration};

use serde_json::{Value, json};
use ureq::{Agent, Proxy};

use super::{
    ChatOutcome, Client, LlmError, StreamEvent,
    stream_io::{MAX_STREAM_BYTES, collect_non_sse_line, finish_non_sse, read_line},
};
use crate::{
    message::{Message, ToolDef},
    provider::Provider,
    sse::{Piece, SseParser, StreamResult},
};

impl Client {
    /// 读 SSE 流直到结束；若服务端返回 HTTP 200 非流式 JSON（正文或错误）也兼容解析（不带 key 脱敏，供测试复用）。
    #[cfg(test)]
    pub(crate) fn read_stream(
        &self,
        reader: impl BufRead,
        on_event: &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        self.read_stream_with_key(reader, "", on_event)
    }

    /// 读 SSE 流直到结束，并在截断错误正文前先完成 `key` 与 URL `userinfo@` 脱敏。
    pub(crate) fn read_stream_with_key(
        &self,
        mut reader: impl BufRead,
        key: &str,
        on_event: &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        let mut parser = SseParser::default();
        let mut keep_going = true;
        let mut usage = None;
        let mut budget = MAX_STREAM_BYTES;
        let mut line = String::new();
        let mut saw_sse_data = false;
        let mut non_sse_body = String::new();
        while read_line(&mut reader, &mut line, &mut budget)? > 0 {
            if let Some(raw_data) = line.strip_prefix("data:") {
                saw_sse_data = true;
                // 用量跟在最后一个数据块里，解析器不关心它。
                if raw_data.contains("\"usage\"")
                    && let Ok(value) = serde_json::from_str::<Value>(raw_data.trim())
                    && let Some(found) = value.get("usage").filter(|u| !u.is_null())
                {
                    usage = Some(found.clone());
                }
            } else {
                collect_non_sse_line(&line, &mut non_sse_body);
            }
            for piece in parser.feed(&line) {
                let event = match piece {
                    // 状态码是 200，读到流里才知道出错，已收到的半截话不值得当成功交出去。
                    Piece::Error(message) => return Err(LlmError::Stream(message)),
                    Piece::Text(text) => StreamEvent::Text(text),
                    Piece::Reasoning(text) => StreamEvent::Reasoning(text),
                    Piece::Tool(call) => StreamEvent::Tool(call),
                };
                if !keep_going {
                    continue;
                }
                keep_going = on_event(event);
            }
            // 回调喊停，或者对端已经说了 [DONE]，就不再等它关连接：有的服务说完并不关。
            if !keep_going || parser.is_done() {
                break;
            }
        }
        if !saw_sse_data {
            return finish_non_sse(parser, &non_sse_body, key, on_event);
        }
        let StreamResult {
            content,
            reasoning,
            tool_calls,
            finish_reason,
        } = parser.finish();
        Ok(ChatOutcome {
            content,
            reasoning,
            tool_calls,
            finish_reason,
            usage,
        })
    }
}

/// 构建 OpenAI 兼容协议请求体，默认注入低延迟思考参数与流式 `stream_options.include_usage`（用户 `extra` 优先）。
#[cfg(test)]
pub(crate) fn build_openai_body(
    provider: &Provider,
    messages: &[Message],
    tools: &[ToolDef],
) -> Value {
    build_openai_body_with_usage(provider, messages, tools, true).0
}

/// 构建 OpenAI 兼容请求体并返回是否由本函数自动注入了 `stream_options`。
pub(super) fn build_openai_body_with_usage(
    provider: &Provider,
    messages: &[Message],
    tools: &[ToolDef],
    include_stream_usage: bool,
) -> (Value, bool) {
    let mut b = json!({"model": provider.model, "messages": messages, "stream": true});
    if !tools.is_empty() {
        b["tools"] = json!(tools);
        b["tool_choice"] = Value::String("auto".into());
    }
    provider.apply_default_latency_params(&mut b);
    let mut auto_injected = false;
    if include_stream_usage && !provider.extra.contains_key("stream_options") {
        b["stream_options"] = json!({"include_usage": true});
        auto_injected = true;
    }
    for (k, v) in &provider.extra {
        b[k] = v.clone();
    }
    if auto_injected && b.get("stream").and_then(Value::as_bool) != Some(true) {
        if let Some(obj) = b.as_object_mut() {
            obj.remove("stream_options");
        }
        auto_injected = false;
    }
    (b, auto_injected)
}

/// 若自动注入的 `stream_options` 在吐出任何增量前被服务端拒绝，则去掉该字段重试一次。
pub(crate) fn run_with_stream_options_fallback(
    build_body: impl Fn(bool) -> (Value, bool),
    mut send_once: impl FnMut(
        &Value,
        &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError>,
    on_event: &mut dyn FnMut(StreamEvent) -> bool,
) -> Result<ChatOutcome, LlmError> {
    let (body, auto_injected) = build_body(true);
    let mut emitted = false;
    let mut wrapped = |ev: StreamEvent| {
        emitted = true;
        on_event(ev)
    };
    let first = send_once(&body, &mut wrapped);
    if auto_injected
        && let Err(ref err) = first
        && should_retry_without_stream_options(err, emitted)
    {
        let (fallback, _) = build_body(false);
        return send_once(&fallback, on_event);
    }
    first
}

pub(crate) fn should_retry_without_stream_options(err: &LlmError, emitted: bool) -> bool {
    if emitted {
        return false;
    }
    match err {
        LlmError::Status(400 | 422, msg) | LlmError::Stream(msg) => {
            is_unsupported_stream_options_error(msg)
        }
        _ => false,
    }
}

pub(crate) fn is_unsupported_stream_options_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("stream_options") || lower.contains("include_usage")
}

/// 两个 agent 共用的底子：非 2xx 不当错误抛，好把服务端的说明读出来。
/// 代理显式传进来：不传的话 ureq 会自己去读环境变量，测试连本机时就被绕去了代理。
pub(super) fn base_config(
    proxy: Option<Proxy>,
) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Agent::config_builder()
        // ureq 3.6 的超时默认全是 None。域名解析不设上限的话，解析器一卡住就只剩系统自己那套重试。
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .proxy(proxy)
}
