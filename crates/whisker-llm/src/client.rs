//! HTTP 客户端：发请求、读流、把增量交给回调。阻塞式，放在工作线程上跑。
//! 回调返回 false 可以中途取消，长回复不至于把人钉在原地。

use std::{
    io::{BufRead, BufReader},
    time::Duration,
};

use serde_json::{Value, json};
use ureq::{Agent, Proxy};

use crate::{
    message::{Message, ToolDef},
    provider::Provider,
    sse::{Piece, SseParser, StreamResult},
};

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
    /// 聊天用的：总时长不设限，靠每次读的超时发现对端不吭声。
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
        let proxy = Proxy::try_from_env();
        let stream_agent: Agent = base_config(proxy.clone())
            .timeout_global(None)
            .timeout_recv_body(None)
            .timeout_per_read(Some(read_timeout))
            .build()
            .into();
        let quick_agent: Agent = base_config(proxy)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        Ok(Client {
            stream_agent,
            quick_agent,
        })
    }

    /// 问一句，流式收回来。`on_event` 返回 false 时立刻停手，已收到的部分照常返回。
    pub fn chat(
        &self,
        provider: &Provider,
        messages: &[Message],
        tools: &[ToolDef],
        mut on_event: impl FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        let mut body = json!({
            "model": provider.model,
            "messages": messages,
            "stream": true,
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
            body["tool_choice"] = Value::String("auto".into());
        }
        for (key, value) in &provider.extra {
            body[key] = value.clone();
        }
        let mut response = self
            .stream_agent
            .post(provider.chat_url())
            .header("Authorization", format!("Bearer {}", provider.api_key))
            .header("Accept", "text/event-stream")
            .send_json(&body)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let text = response.body_mut().read_to_string().unwrap_or_default();
            return Err(LlmError::Status(status, extract_error(&text)));
        }
        let reader = BufReader::new(response.body_mut().as_reader());
        self.read_stream(reader, &mut on_event)
    }

    /// 读 SSE 流直到结束。拆出来是为了能用一段假流测试。
    pub(crate) fn read_stream(
        &self,
        reader: impl BufRead,
        on_event: &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        let mut parser = SseParser::default();
        let mut keep_going = true;
        let mut usage = None;
        for line in reader.lines() {
            let line = line.map_err(|e| LlmError::Transport(format!("读流失败：{e}")))?;
            // 用量跟在最后一个数据块里，解析器不关心它。
            if let Some(value) = line
                .strip_prefix("data:")
                .and_then(|d| serde_json::from_str::<Value>(d.trim()).ok())
                && let Some(found) = value.get("usage").filter(|u| !u.is_null())
            {
                usage = Some(found.clone());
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
            if !keep_going {
                break;
            }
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

    /// 列出服务商的模型。查不通也不代表不能用，只是没法给用户挑。
    pub fn list_models(&self, provider: &Provider) -> Result<Vec<String>, LlmError> {
        let mut response = self
            .quick_agent
            .get(provider.models_url())
            .header("Authorization", format!("Bearer {}", provider.api_key))
            .call()?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(LlmError::Status(status, extract_error(&text)));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| LlmError::Invalid(format!("回复不是 JSON：{e}")))?;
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
        let outcome = self.chat(provider, &[Message::user("回复一个字：好")], &[], |_| false)?;
        ping_ok(outcome, &provider.model)
    }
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

/// 两个 agent 共用的底子：非 2xx 不当错误抛，好把服务端的说明读出来；代理遵循环境变量。
fn base_config(proxy: Option<Proxy>) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let config = Agent::config_builder()
        // ureq 3.6 的超时默认全是 None。域名解析不设上限的话，解析器一卡住就只剩系统自己那套重试。
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .http_status_as_error(false);
    match proxy {
        Some(proxy) => config.proxy(Some(proxy)),
        None => config,
    }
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
mod tests {
    use super::*;

    fn client() -> Client {
        Client::new(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn reads_a_fake_stream() {
        let stream = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"喵\"},\"finish_reason\":null}]}\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"呜\"},\"finish_reason\":null}]}\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"total_tokens\":9}}\n",
            "data: [DONE]\n",
        );
        let mut events = Vec::new();
        let outcome = client()
            .read_stream(BufReader::new(stream.as_bytes()), &mut |e| {
                events.push(e);
                true
            })
            .unwrap();
        assert_eq!(outcome.content, "喵呜");
        assert_eq!(outcome.finish_reason, "stop");
        assert_eq!(outcome.usage, Some(json!({"total_tokens": 9})));
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn callback_can_cancel() {
        let stream = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"一\"},\"finish_reason\":null}]}\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"二\"},\"finish_reason\":null}]}\n",
        );
        let outcome = client()
            .read_stream(BufReader::new(stream.as_bytes()), &mut |_| false)
            .unwrap();
        assert_eq!(outcome.content, "一");
    }

    #[test]
    fn error_body_is_humanized() {
        assert_eq!(
            extract_error("{\"error\":{\"message\":\"key 无效\"}}"),
            "key 无效"
        );
        assert_eq!(extract_error("{\"msg\":\"余额不足\"}"), "余额不足");
        assert_eq!(extract_error("plain text"), "plain text");
    }

    #[test]
    fn long_error_body_truncates_on_a_char_boundary() {
        // 超过 600 字节的正文按前 200 个字截断。每个字 3 字节时切点必须落在字边上，不能 panic，
        // 也不能切出半个字。
        let body = "余额不足".repeat(100);
        let text = extract_error(&body);
        assert!(text.ends_with('…'));
        let kept = text.trim_end_matches('…').chars().count();
        assert_eq!(kept, 200);
        // 不到 200 个字但超过 600 字节的，比如全是 4 字节的表情，也不能 panic。
        let emoji = "\u{1F600}".repeat(160);
        assert_eq!(extract_error(&emoji), format!("{emoji}…"));
    }

    #[test]
    fn error_inside_the_stream_fails_the_chat() {
        let stream = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"你\"},\"finish_reason\":null}]}\n",
            "data: {\"error\":{\"code\":\"1301\",\"message\":\"内容不安全\"}}\n",
        );
        let err = client()
            .read_stream(BufReader::new(stream.as_bytes()), &mut |_| true)
            .unwrap_err();
        assert_eq!(err, LlmError::Stream("内容不安全".into()));
    }

    #[test]
    fn ping_needs_at_least_one_piece() {
        let empty = ChatOutcome::default();
        assert!(matches!(
            ping_ok(empty, "m"),
            Err(LlmError::Stream(message)) if message.contains("模型 m")
        ));
        // 思考模型先吐推理、回调就喊停时正文是空的，照样算通。
        let reasoning = ChatOutcome {
            reasoning: "想".into(),
            ..ChatOutcome::default()
        };
        assert_eq!(ping_ok(reasoning, "m").unwrap().reasoning, "想");
    }

    #[test]
    fn invalid_host_is_invalid() {
        let mut provider = Provider::deepseek("k");
        provider.base_url = "no-scheme".into();
        let err = client().ping(&provider).unwrap_err();
        assert!(
            matches!(err, LlmError::Transport(_) | LlmError::Invalid(_)),
            "{err:?}"
        );
    }

    /// 真连一次 DeepSeek。需要环境变量 DEEPSEEK_API_KEY，默认不跑。
    #[test]
    #[ignore]
    fn live_deepseek_tool_call() {
        let key = std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY");
        let mut provider = Provider::deepseek(key);
        if let Ok(model) = std::env::var("DEEPSEEK_MODEL") {
            provider.model = model;
        }
        let tools = [ToolDef::function(
            "drink_water",
            "提醒主人喝水",
            json!({"type":"object","properties":{"sips":{"type":"integer","description":"喝几口"}},"required":["sips"]}),
        )];
        let mut events = Vec::new();
        let outcome = client()
            .chat(
                &provider,
                &[
                    Message::system("你是一只猫。需要主人做事时调用工具。"),
                    Message::user("我该喝水了吗？"),
                ],
                &tools,
                |e| {
                    events.push(e);
                    true
                },
            )
            .unwrap();
        eprintln!(
            "deepseek finish={} content={:?} reasoning={} chars tools={:?}",
            outcome.finish_reason,
            outcome.content,
            outcome.reasoning.chars().count(),
            outcome.tool_calls
        );
        assert!(!outcome.tool_calls.is_empty() || !outcome.content.is_empty());
    }

    /// 真连一次 GLM。需要环境变量 ZHIPU_API_KEY，默认不跑。
    #[test]
    #[ignore]
    fn live_glm_tool_call() {
        let key = std::env::var("ZHIPU_API_KEY").expect("ZHIPU_API_KEY");
        let mut provider = Provider::glm(key);
        if let Ok(model) = std::env::var("ZHIPU_MODEL") {
            provider.model = model;
        }
        let tools = [ToolDef::function(
            "drink_water",
            "提醒主人喝水",
            json!({"type":"object","properties":{"sips":{"type":"integer","description":"喝几口"}},"required":["sips"]}),
        )];
        let outcome = client().ping(&provider).unwrap();
        eprintln!("glm ping content={:?}", outcome.content);
        let outcome = client()
            .chat(
                &provider,
                &[
                    Message::system("你是一只猫。需要主人做事时调用工具。"),
                    Message::user("我该喝水了吗？"),
                ],
                &tools,
                |_| true,
            )
            .unwrap();
        eprintln!(
            "glm finish={} content={:?} tools={:?}",
            outcome.finish_reason, outcome.content, outcome.tool_calls
        );
        assert!(!outcome.tool_calls.is_empty() || !outcome.content.is_empty());
    }
}
