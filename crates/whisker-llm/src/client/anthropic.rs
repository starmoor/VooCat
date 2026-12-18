//! Anthropic Messages API 适配：把通用消息/工具定义转成 `/v1/messages` 请求体，流式与非流式解析见 `stream`。
//! 子模块导航：流式 SSE 与非流式 JSON 响应解析及用量合并 `stream`。

use serde_json::{Value, json};

use crate::{
    message::{Message, Role, ToolDef},
    provider::Provider,
};

mod stream;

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
