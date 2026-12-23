//! Anthropic Messages SSE 流式与非流式 JSON 响应解析及用量合并辅助。

use std::io::BufRead;

use serde_json::Value;

use crate::{
    client::{
        ChatOutcome, Client, LlmError, MAX_STREAM_BYTES, StreamEvent, collect_non_sse_line,
        extract_error_redacted, read_line,
    },
    message::ToolCall,
};

mod non_sse;
use non_sse::{emit_text, finish_non_sse_anthropic, merge_usage};

impl Client {
    /// 供旧单测调用的无密钥入口。
    #[cfg(test)]
    pub(crate) fn read_anthropic_stream(
        &self,
        reader: impl BufRead,
        on_event: &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        self.read_anthropic_stream_with_key(reader, "", on_event)
    }

    /// 读 Anthropic Messages SSE 流（亦兼容 HTTP 200 非流式 JSON 响应），截断错误正文前先脱敏。
    pub(crate) fn read_anthropic_stream_with_key(
        &self,
        mut reader: impl BufRead,
        key: &str,
        on_event: &mut dyn FnMut(StreamEvent) -> bool,
    ) -> Result<ChatOutcome, LlmError> {
        let (mut out, mut tools, mut keep, mut budget) = (
            ChatOutcome::default(),
            Vec::<(usize, String, String, String)>::new(),
            true,
            MAX_STREAM_BYTES,
        );
        let (mut line, mut saw_sse, mut non_sse) = (String::new(), false, String::new());
        while read_line(&mut reader, &mut line, &mut budget)? > 0 {
            let Some(raw) = line.strip_prefix("data:") else {
                collect_non_sse_line(&line, &mut non_sse);
                continue;
            };
            saw_sse = true;
            let payload = raw.trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(payload) else {
                continue;
            };
            let idx = v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            match v.get("type").and_then(Value::as_str).unwrap_or("") {
                "error" => return Err(LlmError::Stream(extract_error_redacted(payload, key))),
                "message_start" => {
                    if let Some(u) = v.pointer("/message/usage").filter(|u| !u.is_null()) {
                        merge_usage(&mut out.usage, u);
                    }
                }
                "content_block_start" => {
                    if let Some(cb) = v.get("content_block") {
                        match cb.get("type").and_then(Value::as_str).unwrap_or("") {
                            "tool_use" => {
                                let id = cb.get("id").and_then(Value::as_str).unwrap_or("").into();
                                let name =
                                    cb.get("name").and_then(Value::as_str).unwrap_or("").into();
                                let init = cb
                                    .get("input")
                                    .filter(|i| i.as_object().is_some_and(|m| !m.is_empty()))
                                    .map(Value::to_string)
                                    .unwrap_or_default();
                                tools.push((idx, id, name, init));
                            }
                            "text" => emit_text(
                                &mut out.content,
                                cb.get("text").and_then(Value::as_str),
                                &mut keep,
                                on_event,
                                false,
                            ),
                            "thinking" => emit_text(
                                &mut out.reasoning,
                                cb.get("thinking").and_then(Value::as_str),
                                &mut keep,
                                on_event,
                                true,
                            ),
                            _ => {}
                        }
                    }
                }
                "content_block_delta" => {
                    if let Some(d) = v.get("delta") {
                        match d.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text_delta" => emit_text(
                                &mut out.content,
                                d.get("text").and_then(Value::as_str),
                                &mut keep,
                                on_event,
                                false,
                            ),
                            "thinking_delta" => emit_text(
                                &mut out.reasoning,
                                d.get("thinking").and_then(Value::as_str),
                                &mut keep,
                                on_event,
                                true,
                            ),
                            "input_json_delta" => {
                                if let Some(p) = d.get("partial_json").and_then(Value::as_str)
                                    && let Some(s) = tools.iter_mut().find(|t| t.0 == idx)
                                {
                                    s.3.push_str(p);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "content_block_stop" => {
                    if let Some(pos) = tools.iter().position(|t| t.0 == idx) {
                        let (_, id, name, args) = tools.remove(pos);
                        let call = ToolCall::new(
                            id,
                            name,
                            if args.is_empty() { "{}".into() } else { args },
                        );
                        out.tool_calls.push(call.clone());
                        if keep {
                            keep = on_event(StreamEvent::Tool(call));
                        }
                    }
                }
                "message_delta" => {
                    if let Some(r) = v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                        out.finish_reason = r.into();
                    }
                    if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
                        merge_usage(&mut out.usage, u);
                    }
                }
                "message_stop" => break,
                _ => {}
            }
            if !keep {
                break;
            }
        }
        if !saw_sse {
            return finish_non_sse_anthropic(&non_sse, key, on_event);
        }
        for (_, id, name, args) in tools {
            if name.is_empty() {
                continue;
            }
            let call = ToolCall::new(id, name, if args.is_empty() { "{}".into() } else { args });
            out.tool_calls.push(call.clone());
            if keep {
                keep = on_event(StreamEvent::Tool(call));
            }
        }
        Ok(out)
    }
}
