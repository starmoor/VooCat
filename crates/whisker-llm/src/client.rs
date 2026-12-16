//! HTTP 客户端：发请求，读流，把增量交给回调。阻塞式，放在工作线程上跑。
//! 回调返回 false 可以中途取消，长回复不至于把人钉在原地。
//! 子模块导航：Anthropic 协议适配 anthropic、流读取与错误脱敏辅助 stream_io。

use std::{
    io::{BufRead, BufReader},
    time::Duration,
};

use serde_json::{Value, json};
use ureq::{Agent, Proxy};

mod anthropic;
mod stream_io;

use crate::{
    message::{Message, ToolDef},
    provider::Provider,
    sse::{Piece, SseParser, StreamResult},
};
use anthropic::build_anthropic_body;
use stream_io::{
    MAX_ERROR_BODY_BYTES, MAX_STREAM_BYTES, collect_non_sse_line, finish_non_sse, ping_ok,
    read_bounded, read_line,
};
#[cfg(test)]
use stream_io::{MAX_LINE_BYTES, extract_error};
pub(crate) use stream_io::{extract_error_redacted, redact_error_text};

/// 一条流从头到尾最长读多久。每次读各有超时，可对端每隔几十秒滴一个字节就能把工作线程永远钉住，
/// 排着的问题永远等不到回话。一句回复几秒到一两分钟，十分钟封顶，只拦赖着不结束的流。
const MAX_STREAM_TIME: Duration = Duration::from_secs(600);
/// 模型列表的正文最多读多少字节。大服务商的列表带元数据能到上百 KB，给 1 MiB。
const MAX_MODELS_BODY_BYTES: usize = 1024 * 1024;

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

#[derive(Debug, Clone)]
pub struct Client {
    /// 聊天用的：每次读各有超时，另外给整条流一个宽松的总上限兜底。
    stream_agent: Agent,
    /// 查模型、探活这类短请求用的：整体限时。
    quick_agent: Agent,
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
    fn redacted(self, key: &str) -> LlmError {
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

impl Client {
    /// 建一个客户端。默认遵循环境变量里的代理，Windows 那台机器靠它出网。
    /// `read_timeout` 是每一次网络读的上限，不是整条流的上限：等第一个字与等下一段都受它管，
    /// 思考模型开口前可能要好几秒，别设得太短。
    pub fn new(read_timeout: Duration) -> Result<Client, LlmError> {
        Ok(Client::build(
            read_timeout,
            MAX_STREAM_TIME,
            Proxy::try_from_env(),
        ))
    }

    /// `stream_time` 是整条流的总上限，测试传短的；`proxy` 传 None 是真的不用代理，测试连本机时要这样。
    fn build(read_timeout: Duration, stream_time: Duration, proxy: Option<Proxy>) -> Client {
        let stream_agent: Agent = base_config(proxy.clone())
            .timeout_global(None)
            // 总时长平时碰不到，靠它兜住每次读都等得到、却永远不结束的流。
            .timeout_recv_body(Some(stream_time))
            .timeout_per_read(Some(read_timeout))
            .build()
            .into();
        let quick_agent: Agent = base_config(proxy)
            .timeout_global(Some(Duration::from_secs(30).min(stream_time)))
            .timeout_per_read(Some(read_timeout))
            .build()
            .into();
        Client {
            stream_agent,
            quick_agent,
        }
    }

    /// 问一句，流式收回来。按 `base_url` 自动走 OpenAI 兼容或 Anthropic Messages 协议；`on_event` 返回 false 时立刻停手。
    pub fn chat(
        &self,
        provider: &Provider,
        messages: &[Message],
        tools: &[ToolDef],
        on_event: impl FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        self.chat_with_agent(&self.stream_agent, provider, messages, tools, on_event)
    }

    fn chat_with_agent(
        &self,
        agent: &Agent,
        provider: &Provider,
        messages: &[Message],
        tools: &[ToolDef],
        mut on_event: impl FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        let is_anthropic = provider.is_anthropic_endpoint();
        run_with_stream_options_fallback(
            |include_usage| {
                if is_anthropic {
                    (build_anthropic_body(provider, messages, tools), false)
                } else {
                    build_openai_body_with_usage(provider, messages, tools, include_usage)
                }
            },
            |body, emit| self.send_chat_once(agent, provider, is_anthropic, body, emit),
            &mut on_event,
        )
    }

    fn send_chat_once(
        &self,
        agent: &Agent,
        provider: &Provider,
        is_anthropic: bool,
        body: &Value,
        on_event: &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        let key = provider.api_key.as_str();
        let mut req = agent
            .post(provider.chat_url())
            .header("Authorization", format!("Bearer {key}"))
            .header("Accept", "text/event-stream");
        if is_anthropic {
            req = req
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01");
        }
        let mut response = req
            .send_json(body)
            .map_err(|e| LlmError::from(e).redacted(key))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let mut body = response.body_mut().as_reader();
            let text = read_bounded(&mut body, MAX_ERROR_BODY_BYTES)
                .unwrap_or_else(|e| format!("（错误正文读不出来：{e}）"));
            return Err(LlmError::Status(status, extract_error_redacted(&text, key)));
        }
        let reader = BufReader::new(response.body_mut().as_reader());
        let res = if is_anthropic {
            self.read_anthropic_stream_with_key(reader, key, on_event)
        } else {
            self.read_stream_with_key(reader, key, on_event)
        };
        res.map_err(|e| e.redacted(key))
    }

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

    /// 列出服务商的模型。查不通也不代表能用，只是没法给用户挑。
    pub fn list_models(&self, provider: &Provider) -> Result<Vec<String>, LlmError> {
        let key = provider.api_key.as_str();
        let mut req = self
            .quick_agent
            .get(provider.models_url())
            .header("Authorization", format!("Bearer {key}"));
        if provider.is_anthropic_endpoint() {
            req = req
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01");
        }
        let mut response = req.call().map_err(|e| LlmError::from(e).redacted(key))?;
        let status = response.status().as_u16();
        let mut body = response.body_mut().as_reader();
        let text = read_bounded(&mut body, MAX_MODELS_BODY_BYTES)
            .map_err(|e| LlmError::Transport(format!("模型列表读不回来：{e}")).redacted(key))?;
        if !(200..300).contains(&status) {
            return Err(LlmError::Status(status, extract_error_redacted(&text, key)));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| LlmError::Invalid(format!("回复不是 JSON：{e}")).redacted(key))?;
        let models = value
            .get("data")
            .and_then(Value::as_array)
            .map(|list| {
                let mut ids: Vec<String> = list
                    .iter()
                    .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                    .collect();
                ids.sort();
                ids
            })
            .unwrap_or_default();
        Ok(models)
    }

    /// 最小的一句话测试：能不能连上、key 对不对、模型在不在。
    /// 收到第一片就停，不多花 token。所以 `content` 可能是空的，比如思考模型先吐的是推理。
    pub fn ping(&self, provider: &Provider) -> Result<ChatOutcome, LlmError> {
        let outcome = self.chat_with_agent(
            &self.quick_agent,
            provider,
            &[Message::user("回复一个字：好")],
            &[],
            |_| false,
        )?;
        ping_ok(outcome, &provider.model)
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
fn build_openai_body_with_usage(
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
fn base_config(proxy: Option<Proxy>) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Agent::config_builder()
        // ureq 3.6 的超时默认全是 None。域名解析不设上限的话，解析器一卡住就只剩系统自己那套重试。
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .proxy(proxy)
}

#[cfg(test)]
mod redact_tests;
#[cfg(test)]
mod tests;
