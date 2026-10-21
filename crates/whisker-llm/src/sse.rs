//! SSE 流的解析：把一行行 `data:` 攒成文字、推理与工具调用。
//! 只认 chat/completions 的增量格式，两家服务商在这一点上是一样的。

use std::collections::BTreeMap;

use serde_json::Value;

use crate::message::ToolCall;

/// 攒到一半的工具调用。参数是一片片下发的，按 `index` 拼回去。
#[derive(Debug, Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

/// 一条流可以推给调用方的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// 正文片段。
    Text(String),
    /// 推理片段，DeepSeek 与 GLM 的思考过程。
    Reasoning(String),
    /// 一个工具调用凑齐了。
    Tool(ToolCall),
    /// 服务端把错误包在流里发来，比如内容安全拦截。HTTP 状态是 200，它不是内容。
    Error(String),
}

/// 流结束后的汇总。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StreamResult {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: String,
}

/// 逐行喂给解析器。
#[derive(Debug, Default)]
pub struct SseParser {
    calls: BTreeMap<u64, PartialCall>,
    result: StreamResult,
    done: bool,
}

impl SseParser {
    /// 喂一行。返回这一行里推出来的事。收到 `[DONE]` 后再喂会返回空。
    pub fn feed(&mut self, line: &str) -> Vec<Piece> {
        if self.done {
            return Vec::new();
        }
        let Some(data) = line.strip_prefix("data:") else {
            return Vec::new();
        };
        let data = data.trim();
        if data.is_empty() {
            return Vec::new();
        }
        if data == "[DONE]" {
            self.done = true;
            // 没收到 finish_reason 也要把工具调用交出去。
            return self.flush_calls();
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            return Vec::new();
        };
        self.feed_value(&value)
    }

    /// 解析单个 JSON 数据块（兼容 SSE `delta` 与非流式 `message` 格式）。
    pub(crate) fn feed_value(&mut self, value: &Value) -> Vec<Piece> {
        if self.done {
            return Vec::new();
        }
        // 错误有时也包在流里或 HTTP 200 JSON 里。单独交出去，混进推理内容就成了假成功。
        if let Some(message) = extract_stream_error(value) {
            return vec![Piece::Error(message)];
        }
        let mut pieces = Vec::new();
        let Some(choice) = value.pointer("/choices/0") else {
            return pieces;
        };
        let is_message = choice.get("delta").is_none() && choice.get("message").is_some();
        if let Some(node) = choice.get("delta").or_else(|| choice.get("message")) {
            if let Some(reason) = node
                .get("reasoning_content")
                .or_else(|| node.get("reasoning"))
                .and_then(extract_text)
            {
                self.result.reasoning.push_str(&reason);
                pieces.push(Piece::Reasoning(reason));
            }
            if let Some(text) = node.get("content").and_then(extract_text) {
                self.result.content.push_str(&text);
                pieces.push(Piece::Text(text));
            }
            if let Some(calls) = node.get("tool_calls").and_then(Value::as_array) {
                for (pos, call) in calls.iter().enumerate() {
                    let index = call
                        .get("index")
                        .and_then(Value::as_u64)
                        .unwrap_or(pos as u64);
                    let slot = self.calls.entry(index).or_default();
                    if let Some(id) = call.get("id").and_then(Value::as_str) {
                        slot.id.push_str(id);
                    }
                    if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                        slot.name.push_str(name);
                    }
                    if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str)
                    {
                        slot.arguments.push_str(args);
                    }
                }
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.result.finish_reason = reason.to_string();
        }
        if self.result.finish_reason == "tool_calls" || is_message {
            pieces.extend(self.flush_calls());
        }
        pieces
    }

    fn flush_calls(&mut self) -> Vec<Piece> {
        let calls = std::mem::take(&mut self.calls);
        let mut pieces = Vec::new();
        for (_, partial) in calls {
            if partial.name.is_empty() {
                continue;
            }
            let call = ToolCall::new(partial.id, partial.name, partial.arguments);
            self.result.tool_calls.push(call.clone());
            pieces.push(Piece::Tool(call));
        }
        pieces
    }

    /// 流结束后取走汇总。还没交出去的工具调用也在这里交出去。
    pub fn finish(mut self) -> StreamResult {
        self.flush_calls();
        self.result
    }

    /// 对端是否已经说过 `[DONE]`。说过就不用再等它关连接。
    pub fn is_done(&self) -> bool {
        self.done
    }
}

fn extract_stream_error(value: &Value) -> Option<String> {
    if let Some(msg) = value
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| value.get("error").and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
    {
        return Some(msg.to_string());
    }
    if value.get("choices").is_none()
        && let Some(msg) = value
            .get("msg")
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
    {
        return Some(msg.to_string());
    }
    None
}

fn extract_text(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return (!s.is_empty()).then(|| s.to_string());
    }
    if let Some(arr) = value.as_array() {
        let mut out = String::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                out.push_str(t);
            }
        }
        return (!out.is_empty()).then_some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulates_text_and_reasoning() {
        let mut p = SseParser::default();
        let pieces: Vec<_> = [
            r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":""},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"reasoning_content":"想一下"},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"content":"你好"},"finish_reason":null}]}"#,
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"呀\"},\"finish_reason\":\"stop\"}]}",
            "data: [DONE]",
        ]
        .into_iter()
        .flat_map(|l| p.feed(l))
        .collect();
        assert_eq!(
            pieces,
            vec![
                Piece::Reasoning("想一下".into()),
                Piece::Text("你好".into()),
                Piece::Text("呀".into())
            ]
        );
        let result = p.finish();
        assert_eq!(result.content, "你好呀");
        assert_eq!(result.reasoning, "想一下");
        assert_eq!(result.finish_reason, "stop");
        assert!(result.tool_calls.is_empty());
    }

    #[test]
    fn assembles_split_tool_arguments() {
        let mut p = SseParser::default();
        let lines = [
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"drink","arguments":""}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"sips\":"}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"3}"}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "data: [DONE]",
        ];
        let mut pieces = Vec::new();
        for line in lines {
            pieces.extend(p.feed(line));
        }
        assert_eq!(pieces.len(), 1);
        match &pieces[0] {
            Piece::Tool(call) => {
                assert_eq!(call.id, "call_a");
                assert_eq!(call.function.name, "drink");
                assert_eq!(call.arguments_json(), Some(serde_json::json!({"sips":3})));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(p.finish().tool_calls.len(), 1);
    }

    #[test]
    fn ignores_noise_and_stops_after_done() {
        let mut p = SseParser::default();
        assert!(p.feed(": keep-alive").is_empty());
        assert!(p.feed("event: message").is_empty());
        assert!(p.feed("data: not json").is_empty());
        assert!(p.feed("data: [DONE]").is_empty());
        assert!(
            p.feed(r#"data: {"choices":[{"delta":{"content":"late"}}]}"#)
                .is_empty()
        );
    }

    #[test]
    fn error_inside_the_stream_is_not_content() {
        let mut p = SseParser::default();
        assert_eq!(
            p.feed(r#"data: {"error":{"code":"1301","message":"内容不安全"}}"#),
            vec![Piece::Error("内容不安全".into())]
        );
        assert_eq!(
            p.feed(r#"data: {"error":"overloaded"}"#),
            vec![Piece::Error("overloaded".into())]
        );
        // 没有文案的 error 对象不当错误，免得把正常数据块误判。
        assert!(p.feed(r#"data: {"error":null,"choices":[]}"#).is_empty());
    }

    #[test]
    fn tool_call_without_finish_reason_is_still_delivered() {
        let mut p = SseParser::default();
        p.feed(r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c","function":{"name":"f","arguments":"{}"}}]},"finish_reason":null}]}"#);
        let pieces = p.feed("data: [DONE]");
        assert!(matches!(pieces.as_slice(), [Piece::Tool(_)]));
    }

    #[test]
    fn supports_reasoning_alias_and_content_part_array() {
        let mut p = SseParser::default();
        let pieces: Vec<_> = [
            r#"data: {"choices":[{"delta":{"reasoning":"先想一步"},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{"content":[{"type":"text","text":"早安"},{"type":"text","text":"喵"}]},"finish_reason":"stop"}]}"#,
            "data: [DONE]",
        ]
        .into_iter()
        .flat_map(|l| p.feed(l))
        .collect();
        assert_eq!(
            pieces,
            vec![
                Piece::Reasoning("先想一步".into()),
                Piece::Text("早安喵".into()),
            ]
        );
        let res = p.finish();
        assert_eq!(res.reasoning, "先想一步");
        assert_eq!(res.content, "早安喵");
    }
}
