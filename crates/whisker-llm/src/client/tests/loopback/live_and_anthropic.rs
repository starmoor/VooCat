//! 可选真机联网工具调用与 Anthropic 端点协议回环测试。

use std::io::Write;

use super::super::super::*;
use super::{client, local, serve, start_stream};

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

#[test]
fn anthropic_endpoint_hits_v1_messages_with_headers() {
    let base = serve(|stream, req| {
        let text = String::from_utf8_lossy(req);
        assert!(
            text.starts_with("POST /api/anthropic/v1/messages "),
            "{text}"
        );
        let lower = text.to_ascii_lowercase();
        assert!(lower.contains("x-api-key: sk-anth-123"), "{text}");
        assert!(lower.contains("anthropic-version: 2023-06-01"), "{text}");
        assert!(!text.contains("tool_stream"), "{text}");
        start_stream(stream);
        let _ = stream.write_all(
            b"data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"\xE5\x96\xB5\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n",
        );
    });
    let mut provider = Provider::glm("sk-anth-123");
    provider.base_url = format!("{base}/api/anthropic");
    let out = local(Duration::from_secs(5), Duration::from_secs(10))
        .chat(&provider, &[Message::user("在吗")], &[], |_| true)
        .unwrap();
    assert_eq!(out.content, "喵");
}
