//! HTTP 客户端：发请求，读流，把增量交给回调。阻塞式，放在工作线程上跑。
//! 回调返回 false 可以中途取消，长回复不至于把人钉在原地。
//! 子模块导航：Anthropic 协议适配 `anthropic`、OpenAI 请求体与流读取 `openai`、流读取与错误脱敏辅助 `stream_io`、公共类型与错误 `types`。

use std::{io::BufReader, time::Duration};

use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use ureq::{Agent, Proxy};

mod anthropic;
mod openai;
mod stream_io;
mod types;

use crate::{
    message::{Message, ToolDef},
    provider::Provider,
};
use anthropic::build_anthropic_body;
#[cfg(test)]
pub(crate) use openai::build_openai_body;
pub(crate) use openai::run_with_stream_options_fallback;
use openai::{base_config, build_openai_body_with_usage};
#[cfg(test)]
pub(crate) use openai::{is_unsupported_stream_options_error, should_retry_without_stream_options};
use stream_io::{
    MAX_ERROR_BODY_BYTES, MAX_STREAM_BYTES, collect_non_sse_line, ping_ok, read_bounded, read_line,
};
#[cfg(test)]
use stream_io::{MAX_LINE_BYTES, extract_error};
pub(crate) use stream_io::{extract_error_redacted, redact_error_text};
pub use types::{ChatOutcome, LlmError, StreamEvent};

/// 一条流从头到尾最长读多久。每次读各有超时，可对端每隔几十秒滴一个字节就能把工作线程永远钉住，
/// 排着的问题永远等不到回话。一句回复几秒到一两分钟，十分钟封顶，只拦赖着不结束的流。
const MAX_STREAM_TIME: Duration = Duration::from_secs(600);
/// 模型列表的正文最多读多少字节。大服务商的列表带元数据能到上百 KB，给 1 MiB。
const MAX_MODELS_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Client {
    /// 聊天用的：每次读各有超时，另外给整条流一个宽松的总上限兜底。
    stream_agent: Agent,
    /// 查模型、探活这类短请求用的：整体限时。
    quick_agent: Agent,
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

#[cfg(test)]
mod redact_tests;
#[cfg(test)]
mod tests;
