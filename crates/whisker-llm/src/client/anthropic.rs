//! Anthropic Messages API 适配：把通用消息/工具定义转成 `/v1/messages` 请求体，并解析流式 SSE 与非流式 JSON 响应。

use std::io::BufRead;

use serde_json::{Value, json};

use super::{
    ChatOutcome, Client, LlmError, MAX_STREAM_BYTES, StreamEvent, collect_non_sse_line,
    extract_error_redacted, read_line,
};
use crate::{
    message::{Message, Role, ToolCall, ToolDef},
    provider::Provider,
};

/// 将通用对话消息与工具定义转换为 Anthropic Messages API 请求体。
pub(crate) fn build_anthropic_body(
    provider: &Provider,
    messages: &[Message],
    tools: &[ToolDef],
) -> Value {
    let (mut sys, mut out_msgs) = (Vec::new(), Vec::<Value>::new());
    for m in messages {
        match m.role {
            Role::System if !m.content.trim().is_empty() => sys.push(m.content.as_str()),
            Role::System => {}
            Role::User => out_msgs.push(json!({"role": "user", "content": m.content})),
            Role::Assistant if m.tool_calls.is_empty() => {
                out_msgs.push(json!({"role": "assistant", "content": m.content}))
            }
            Role::Assistant => {
                let mut blocks = Vec::new();
                if !m.content.is_empty() {
                    blocks.push(json!({"type": "text", "text": m.content}));
                }
                for tc in &m.tool_calls {
                    let input = tc.arguments_json().unwrap_or_else(|| json!({}));
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": tc.id,
                        "name": tc.function.name,
                        "input": input,
                    }));
                }
                out_msgs.push(json!({"role": "assistant", "content": blocks}));
            }
            Role::Tool => {
                let block = json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id,
                    "content": m.content,
                });
                if let Some(last) = out_msgs.last_mut()
                    && last.get("role").and_then(Value::as_str) == Some("user")
                    && let Some(arr) = last.get_mut("content").and_then(Value::as_array_mut)
                {
                    arr.push(block);
                } else {
                    out_msgs.push(json!({"role": "user", "content": [block]}));
                }
            }
        }
    }
    let default_max_tokens = if provider.is_forced_thinking_glm() {
        1024
    } else {
        512
    };
    let mut body = json!({
        "model": provider.model,
        "max_tokens": default_max_tokens,
        "messages": out_msgs,
        "stream": true,
    });
    if !sys.is_empty() {
        body["system"] = Value::String(sys.join("\n\n"));
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(
            tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.function.name,
                        "description": t.function.description,
                        "input_schema": t.function.parameters.clone().unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                    })
                })
                .collect(),
        );
    }
    provider.apply_default_latency_params(&mut body);
    for (k, v) in &provider.extra {
        if !matches!(
            k.as_str(),
            "tool_stream" | "stream_options" | "response_format"
        ) {
            body[k] = v.clone();
        }
    }
    body
}

fn emit_text(
    out: &mut String,
    text: Option<&str>,
    keep: &mut bool,
    on_event: &mut dyn FnMut(StreamEvent) -> bool,
    reasoning: bool,
) {
    let Some(t) = text.filter(|s| !s.is_empty()) else {
        return;
    };
    out.push_str(t);
    if *keep {
        let ev = if reasoning {
            StreamEvent::Reasoning(t.into())
        } else {
            StreamEvent::Text(t.into())
        };
        *keep = on_event(ev);
    }
}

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
            out.tool_calls.push(ToolCall::new(
                id,
                name,
                if args.is_empty() { "{}".into() } else { args },
            ));
        }
        Ok(out)
    }
}

fn finish_non_sse_anthropic(
    body: &str,
    key: &str,
    on_event: &mut dyn FnMut(StreamEvent) -> bool,
) -> Result<ChatOutcome, LlmError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LlmError::Stream("服务端返回空响应".into()));
    }
    let v = serde_json::from_str::<Value>(trimmed).map_err(|_| {
        LlmError::Stream(format!(
            "响应不是 SSE 流：{}",
            extract_error_redacted(trimmed, key)
        ))
    })?;
    if v.get("type").and_then(Value::as_str) == Some("error") || v.get("error").is_some() {
        return Err(LlmError::Stream(extract_error_redacted(trimmed, key)));
    }
    let (mut out, mut keep) = (
        ChatOutcome {
            finish_reason: v
                .get("stop_reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
            usage: v.get("usage").filter(|u| !u.is_null()).cloned(),
            ..ChatOutcome::default()
        },
        true,
    );
    for b in v
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match b.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => emit_text(
                &mut out.content,
                b.get("text").and_then(Value::as_str),
                &mut keep,
                on_event,
                false,
            ),
            "thinking" => emit_text(
                &mut out.reasoning,
                b.get("thinking").and_then(Value::as_str),
                &mut keep,
                on_event,
                true,
            ),
            "tool_use" => {
                let call = ToolCall::new(
                    b.get("id").and_then(Value::as_str).unwrap_or(""),
                    b.get("name").and_then(Value::as_str).unwrap_or(""),
                    b.get("input").map_or_else(|| "{}".into(), Value::to_string),
                );
                out.tool_calls.push(call.clone());
                if keep {
                    keep = on_event(StreamEvent::Tool(call));
                }
            }
            _ => {}
        }
    }
    if out.content.is_empty() && out.reasoning.is_empty() && out.tool_calls.is_empty() {
        return Err(LlmError::Stream(format!(
            "非流式响应无有效内容：{}",
            extract_error_redacted(trimmed, key)
        )));
    }
    Ok(out)
}

/// 合并 Anthropic 流式事件中的 `usage` 字段，保留已有非空键并忽略 `null` 值。
fn merge_usage(slot: &mut Option<Value>, incoming: &Value) {
    let Some(incoming_obj) = incoming.as_object() else {
        return;
    };
    match slot.as_mut().and_then(Value::as_object_mut) {
        Some(existing) => {
            for (k, v) in incoming_obj {
                if !v.is_null() {
                    existing.insert(k.clone(), v.clone());
                }
            }
        }
        None => {
            let filtered: serde_json::Map<String, Value> = incoming_obj
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if !filtered.is_empty() {
                *slot = Some(Value::Object(filtered));
            }
        }
    }
}

#[cfg(test)]
mod latency_tests {
    use super::*;
    use crate::client::build_openai_body;

    #[test]
    fn glm_latency_defaults_match_model_family_and_respect_extra_override() {
        let mut glm54 = Provider::glm("k");
        glm54.model = "glm-5.4".into();
        let b_oai = build_openai_body(&glm54, &[Message::user("hi")], &[]);
        assert_eq!(b_oai["thinking"], json!({"type": "enabled"}));
        assert_eq!(b_oai["reasoning_effort"], "low");

        let mut glm53 = Provider::glm("k");
        glm53.model = "glm-5.3-flash".into();
        let b_anth = build_anthropic_body(&glm53, &[Message::user("hi")], &[]);
        assert_eq!(b_anth["thinking"], json!({"type": "enabled"}));
        assert_eq!(b_anth["reasoning_effort"], "low");
        assert_eq!(b_anth["max_tokens"], 1024);

        let mut glm47 = Provider::glm("k");
        glm47.model = "glm-4.7-flash".into();
        let b_47 = build_anthropic_body(&glm47, &[Message::user("hi")], &[]);
        assert_eq!(b_47["thinking"], json!({"type": "disabled"}));
        assert!(b_47.get("reasoning_effort").is_none());
        assert_eq!(b_47["max_tokens"], 512);

        let ds = Provider::deepseek("k");
        let b_ds = build_openai_body(&ds, &[Message::user("hi")], &[]);
        assert!(b_ds.get("thinking").is_none());
        assert!(b_ds.get("reasoning_effort").is_none());

        glm54
            .extra
            .insert("reasoning_effort".into(), json!("medium"));
        glm54.extra.insert("max_tokens".into(), json!(2048));
        let b_ov = build_anthropic_body(&glm54, &[Message::user("hi")], &[]);
        assert_eq!(b_ov["reasoning_effort"], "medium");
        assert_eq!(b_ov["max_tokens"], 2048);
    }
}
