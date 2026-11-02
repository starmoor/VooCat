//! HTTP 客户端：发请求，读流，把增量交给回调。阻塞式，放在工作线程上跑。
//! 回调返回 false 可以中途取消，长回复不至于把人钉在原地。

use std::{
    io::{self, BufRead, BufReader, Read},
    time::Duration,
};

use serde_json::{Value, json};
use ureq::{Agent, Proxy};

mod anthropic;

use crate::{
    message::{Message, ToolDef},
    provider::Provider,
    sse::{Piece, SseParser, StreamResult},
};
use anthropic::build_anthropic_body;

/// 一条流从头到尾最长读多久。每次读各有超时，可对端每隔几十秒滴一个字节就能把工作线程永远钉住，
/// 排着的问题永远等不到回话。一句回复几秒到一两分钟，十分钟封顶，只拦赖着不结束的流。
const MAX_STREAM_TIME: Duration = Duration::from_secs(600);
/// 一条流最多读多少字节。连推理带工具参数的回复也就几十 KB，再多的只会是发疯的服务端。
const MAX_STREAM_BYTES: u64 = 4 * 1024 * 1024;
/// 单行最多多少字节。对端不换行一直发的话，不设上限这一行会一直长下去。
const MAX_LINE_BYTES: u64 = 1024 * 1024;
/// 非 2xx 的正文最多读多少字节。`extract_error` 只看前 600 个字节；不设上限的话，
/// 服务端没完没了地回错误页，工作线程就一路读进内存。回环上实测无上限的读法读了 64 秒才返回，
/// 那套配置里整条流的总时长是 30 秒，并没有止住它，原因没查。
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
/// 模型列表的正文最多读多少字节。大服务商的列表带元数据能到上百 KB，给 1 MiB。
const MAX_MODELS_BODY_BYTES: usize = 1024 * 1024;
/// 短于这个长度的 key 不打码：换了会把消息里碰巧相同的字也吃掉。真 key 都远比它长。
const MIN_KEY_TO_REDACT: usize = 4;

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
        let body = if is_anthropic {
            build_anthropic_body(provider, messages, tools)
        } else {
            build_openai_body(provider, messages, tools)
        };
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
            .send_json(&body)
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
            self.read_anthropic_stream_with_key(reader, key, &mut on_event)
        } else {
            self.read_stream_with_key(reader, key, &mut on_event)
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

/// 构建 OpenAI 兼容协议请求体，自动为智谱 GLM 系列注入低延迟默认思考参数（用户 `extra` 优先）。
pub(crate) fn build_openai_body(
    provider: &Provider,
    messages: &[Message],
    tools: &[ToolDef],
) -> Value {
    let mut b = json!({"model": provider.model, "messages": messages, "stream": true});
    if !tools.is_empty() {
        b["tools"] = json!(tools);
        b["tool_choice"] = Value::String("auto".into());
    }
    provider.apply_default_latency_params(&mut b);
    for (k, v) in &provider.extra {
        b[k] = v.clone();
    }
    b
}

/// 收集非 SSE 行（跳过空行与 SSE 控制行），用于在整条流不含 `data:` 时识别非流式 JSON 或错误页。
fn collect_non_sse_line(line: &str, out: &mut String) {
    let trimmed = line.trim();
    let is_sse_meta = trimmed.is_empty()
        || trimmed.starts_with(':')
        || trimmed.starts_with("event:")
        || trimmed.starts_with("id:")
        || trimmed.starts_with("retry:");
    if is_sse_meta || out.len() >= MAX_ERROR_BODY_BYTES {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    let remain = MAX_ERROR_BODY_BYTES.saturating_sub(out.len());
    let take = trimmed
        .char_indices()
        .take_while(|&(i, c)| i + c.len_utf8() <= remain)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    out.push_str(&trimmed[..take]);
}

/// 处理 HTTP 200 但未出现任何 `data:` 行的响应：兼容非流式 JSON，识别内嵌错误与空包。
fn finish_non_sse(
    mut parser: SseParser,
    body: &str,
    key: &str,
    on_event: &mut dyn FnMut(StreamEvent) -> bool,
) -> Result<ChatOutcome, LlmError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LlmError::Stream("服务端返回空响应".into()));
    }
    let value = serde_json::from_str::<Value>(trimmed).map_err(|_| {
        LlmError::Stream(format!(
            "响应不是 SSE 流：{}",
            extract_error_redacted(trimmed, key)
        ))
    })?;
    let usage = value.get("usage").filter(|u| !u.is_null()).cloned();
    let mut keep_going = true;
    for piece in parser.feed_value(&value) {
        let event = match piece {
            Piece::Error(message) => return Err(LlmError::Stream(message)),
            Piece::Text(text) => StreamEvent::Text(text),
            Piece::Reasoning(text) => StreamEvent::Reasoning(text),
            Piece::Tool(call) => StreamEvent::Tool(call),
        };
        if keep_going {
            keep_going = on_event(event);
        }
    }
    let result = parser.finish();
    if result.content.is_empty() && result.reasoning.is_empty() && result.tool_calls.is_empty() {
        return Err(LlmError::Stream(format!(
            "非流式响应无有效内容：{}",
            extract_error_redacted(trimmed, key)
        )));
    }
    Ok(ChatOutcome {
        content: result.content,
        reasoning: result.reasoning,
        tool_calls: result.tool_calls,
        finish_reason: result.finish_reason,
        usage,
    })
}

/// ping 的判定：一片内容都没有就不算通。空着回来的流和通了没法分，调用方会误以为 key 没问题。
fn ping_ok(outcome: ChatOutcome, model: &str) -> Result<ChatOutcome, LlmError> {
    if outcome.content.is_empty() && outcome.reasoning.is_empty() && outcome.tool_calls.is_empty() {
        return Err(LlmError::Stream(format!(
            "模型 {model} 没有回话，finish_reason={:?}",
            outcome.finish_reason
        )));
    }
    Ok(outcome)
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

/// 读一行到 `line`，去掉行尾的换行，返回读到的字节数，0 表示流结束了。
/// 一条流总共只能读 `MAX_STREAM_BYTES`，单行另有上限：超了就报错，不让一行或一条流无限长下去。
fn read_line(
    reader: &mut impl BufRead,
    line: &mut String,
    budget: &mut u64,
) -> Result<usize, LlmError> {
    line.clear();
    // 多读一个字节，才分得清“正好到上限”与“超了”。
    let allowed = (*budget).min(MAX_LINE_BYTES) + 1;
    let read = (&mut *reader)
        .take(allowed)
        .read_line(line)
        .map_err(|e| LlmError::Transport(format!("读流失败：{e}")))?;
    *budget = budget.saturating_sub(read as u64);
    if read as u64 == allowed && !(allowed == MAX_LINE_BYTES + 1 && line.ends_with('\n')) {
        // 额度是总上限卡住的，就是整条流太长；是单行上限卡住的，就是这一行一直没换行。
        let message = if allowed == MAX_LINE_BYTES + 1 {
            format!("有一行超过 {MAX_LINE_BYTES} 字节还没有换行")
        } else {
            format!("这条流超过了 {MAX_STREAM_BYTES} 字节")
        };
        return Err(LlmError::Stream(message));
    }
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    Ok(read)
}

/// 读一段定不了长度的正文，最多 `max` 字节，多的丢掉。不是 UTF-8 的字节换成替换符，不因为一个坏字节整段丢掉。
/// 读到一半出错就把原因交出去，由调用方决定是带进错误消息还是报错：以前一律当空串，
/// 超时与断流都被后面那句“不是 JSON”盖住。
fn read_bounded(body: &mut impl Read, max: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    (&mut *body).take(max as u64).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// 将错误文本中的 `api_key` 与 URL `userinfo@` 脱敏。
pub(crate) fn redact_error_text(text: &str, key: &str) -> String {
    let masked = if key.len() >= MIN_KEY_TO_REDACT {
        text.replace(key, "<key>")
    } else {
        text.to_string()
    };
    crate::provider::redact_urls_in_text(&masked)
}

/// 先完成 `key` 与 URL `userinfo@` 脱敏，再提取并截断错误正文，避免截断边界切开密钥导致前缀泄露。
pub(crate) fn extract_error_redacted(body: &str, key: &str) -> String {
    let safe = redact_error_text(body, key);
    redact_error_text(&extract_error(&safe), key)
}

/// 从错误正文里挖出人能看懂的那句。OpenAI 风格是 `error.message`，GLM 有时是顶层 `msg`。
fn extract_error(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.len() > 600 {
        return format!(
            "{}…",
            &trimmed[..trimmed
                .char_indices()
                .take(200)
                .last()
                .map(|(i, c)| i + c.len_utf8())
                .unwrap_or(0)]
        );
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(value) => value
            .pointer("/error/message")
            .or_else(|| value.get("msg"))
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| trimmed.to_string()),
        Err(_) => trimmed.to_string(),
    }
}

#[cfg(test)]
mod redact_tests;
#[cfg(test)]
mod tests;
