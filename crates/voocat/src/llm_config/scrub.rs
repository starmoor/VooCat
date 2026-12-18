//! 大模型配置文件 `llm.toml` 的解析错误摘要与 `api_key` 脱敏工具。

use std::{io, ops::Range};

use whisker_core::paths::{AppDirs, display_path};

use super::LlmConfig;

pub(super) fn read_optional(dirs: &AppDirs) -> io::Result<Option<LlmConfig>> {
    let path = dirs.config_dir().join("llm.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    toml::from_str(&text).map(Some).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} 读不出来：{}",
                display_path(&path),
                toml_brief(&e, &text)
            ),
        )
    })
}

/// 解析错误的一句话：行列加原因，不带出错那一行的原文。
/// 这条消息会进实例日志。toml 的 Display 会把出错的整行抄进消息，api_key 那一行写了重复键或漏了引号时，
/// key 就跟着进了日志。
pub(super) fn toml_brief(error: &toml::de::Error, text: &str) -> String {
    // 解析器自己的描述是写死的字符串。类型不对时原因由 serde 拼，会带上值本身，
    // 比如 api_key = 12345 报的是 integer `12345`，所以 api_key 那一行的值还要按值再抹一遍。
    let message = scrub_key(error.message(), text);
    let at = error.span().as_ref().and_then(|span| {
        let before = text.get(..span.start)?;
        Some((
            before.matches('\n').count() + 1,
            before
                .rsplit('\n')
                .next()
                .map_or(0, |last| last.chars().count())
                + 1,
            key_at(text, span),
        ))
    });
    match at {
        Some((line, column, Some(key))) if !message.contains(key) => {
            format!("第 {line} 行第 {column} 列，{key} 这一项：{message}")
        }
        Some((line, column, _)) => format!("第 {line} 行第 {column} 列，{message}"),
        None => message,
    }
}

/// 出错位置所在那一行的键名，只取等号前面的部分。值不取：那一行可能就是 api_key。
/// 重复键的错误只说 duplicate key，键名在 Display 里才有，所以这里自己从原文里认。
pub(super) fn key_at<'a>(text: &'a str, span: &Range<usize>) -> Option<&'a str> {
    let line_start = text.get(..span.start)?.rfind('\n').map_or(0, |i| i + 1);
    let line = text.get(line_start..)?.split('\n').next()?.trim_start();
    let (lhs, _) = line.split_once('=')?;
    let name = lhs.trim();
    (!name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
    .then_some(name)
}

fn extract_raw_key(raw: &str) -> &str {
    let trimmed = raw.trim_start();
    fn unclosed(rest: &str) -> &str {
        rest.split(|c: char| c == '#' || c.is_whitespace())
            .next()
            .unwrap_or(rest)
    }
    let value = if let Some(rest) = trimmed.strip_prefix("\"\"\"") {
        rest.split_once("\"\"\"")
            .map_or_else(|| unclosed(rest), |(quoted, _)| quoted)
    } else if let Some(rest) = trimmed.strip_prefix("'''") {
        rest.split_once("'''")
            .map_or_else(|| unclosed(rest), |(quoted, _)| quoted)
    } else if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split_once('"')
            .map_or_else(|| unclosed(rest), |(quoted, _)| quoted)
    } else if let Some(rest) = trimmed.strip_prefix('\'') {
        rest.split_once('\'')
            .map_or_else(|| unclosed(rest), |(quoted, _)| quoted)
    } else {
        unclosed(trimmed)
    };
    value.trim()
}

fn strip_api_key_lhs(line: &str) -> Option<&str> {
    let (lhs, rhs) = line.split_once('=')?;
    let key = lhs.trim();
    matches!(key, "api_key" | "\"api_key\"" | "'api_key'").then_some(rhs)
}

/// 把文件里 `api_key = ...` 的值从消息里抹掉。短于四个字符的不抹：换成占位符会吃掉碰巧相同的字。
pub(super) fn scrub_key(message: &str, text: &str) -> String {
    text.lines()
        .filter_map(strip_api_key_lhs)
        .map(extract_raw_key)
        .filter(|value| value.len() >= 4)
        .fold(message.to_string(), |message, value| {
            message.replace(value, "<key>")
        })
}
