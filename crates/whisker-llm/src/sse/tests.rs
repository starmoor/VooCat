//! SSE 增量解析、分片工具调用拼接、流内错误识别与内容数组兼容测试。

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
