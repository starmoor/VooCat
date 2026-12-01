//! HTTP 流式读取、非 SSE 响应兜底与错误正文脱敏截断辅助。

use std::io::{self, BufRead, Read};

use serde_json::Value;

use super::{ChatOutcome, LlmError, StreamEvent};
use crate::sse::{Piece, SseParser};

/// 一条流最多读多少字节。连推理带工具参数的回复也就几十 KB，再多的只会是发疯的服务端。
pub(super) const MAX_STREAM_BYTES: u64 = 4 * 1024 * 1024;
/// 单行最多多少字节。对端不换行一直发的话，不设上限这一行会一直长下去。
pub(super) const MAX_LINE_BYTES: u64 = 1024 * 1024;
/// 非 2xx 的正文最多读多少字节。`extract_error` 只看前 600 个字节；不设上限的话，
/// 服务端没完没了地回错误页，工作线程就一路读进内存。回环上实测无上限的读法读了 64 秒才返回，
/// 那套配置里整条流的总时长是 30 秒，并没有止住它，原因没查。
pub(super) const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
/// 短于这个长度的 key 不打码：换了会把消息里碰巧相同的字也吃掉。真 key 都远比它长。
const MIN_KEY_TO_REDACT: usize = 4;

/// 收集非 SSE 行（跳过空行与 SSE 控制行），用于在整条流不含 `data:` 时识别非流式 JSON 或错误页。
pub(super) fn collect_non_sse_line(line: &str, out: &mut String) {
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
pub(super) fn finish_non_sse(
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
pub(super) fn ping_ok(outcome: ChatOutcome, model: &str) -> Result<ChatOutcome, LlmError> {
    if outcome.content.is_empty() && outcome.reasoning.is_empty() && outcome.tool_calls.is_empty() {
        return Err(LlmError::Stream(format!(
            "模型 {model} 没有回话，finish_reason={:?}",
            outcome.finish_reason
        )));
    }
    Ok(outcome)
}

/// 读一行到 `line`，去掉行尾的换行，返回读到的字节数，0 表示流结束了。
/// 一条流总共只能读 `MAX_STREAM_BYTES`，单行另有上限：超了就报错，不让一行或一条流无限长下去。
pub(super) fn read_line(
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
pub(super) fn read_bounded(body: &mut impl Read, max: usize) -> io::Result<String> {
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
pub(super) fn extract_error(body: &str) -> String {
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
