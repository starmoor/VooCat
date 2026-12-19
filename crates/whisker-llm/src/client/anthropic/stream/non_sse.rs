//! Anthropic Messages 非流式 JSON 响应解析、文本事件分发与用量合并辅助。

use serde_json::Value;

use crate::{
    client::{ChatOutcome, LlmError, StreamEvent, extract_error_redacted},
    message::ToolCall,
};

pub(super) fn emit_text(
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

pub(super) fn finish_non_sse_anthropic(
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
pub(super) fn merge_usage(slot: &mut Option<Value>, incoming: &Value) {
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
