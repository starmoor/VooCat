//! 大模型配置：`<数据根>/config/llm.toml`。没写配置但环境里有 key 时按预设自动启用。
//! key 只留在内存与配置文件里，日志里永不出现。

use std::{io, ops::Range};

use serde::{Deserialize, Serialize};
use whisker_core::paths::{AppDirs, display_path};
use whisker_llm::{Provider, provider::parse_base_url, redact_url_for_display};

mod models;
#[cfg(test)]
pub use models::format_list_models_error;
pub use models::{fetch_models, fetch_models_for_query, resolve_models_provider};

/// `llm.toml` 的内容。字段不全时按预设补。
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LlmConfig {
    /// 写 false 就完全不调大模型，规则版兜底。不写当作 true。
    pub enabled: Option<bool>,
    /// `deepseek`、`glm` 或 `custom`。
    pub provider: String,
    pub model: Option<String>,
    pub api_key: Option<String>,
    /// 换接口地址时写，比如自建的兼容服务。
    pub base_url: Option<String>,
}

impl std::fmt::Debug for LlmConfig {
    /// 手写 Debug 把 key 打码。配置对象顺手 `{:?}` 进日志，key 就跟着出去了。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmConfig")
            .field("enabled", &self.enabled)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_deref().map(|_| "<隐去>"))
            .field(
                "base_url",
                &self.base_url.as_deref().map(redact_url_for_display),
            )
            .finish()
    }
}

/// 配置好的大模型。
#[derive(Debug, Clone, PartialEq)]
pub struct Llm {
    pub provider: Provider,
    /// 配置来自哪里，进日志用。
    pub source: String,
}

impl Llm {
    pub fn describe(&self) -> String {
        format!("{}/{}", self.provider.name, self.provider.model)
    }
}

fn read_optional(dirs: &AppDirs) -> io::Result<Option<LlmConfig>> {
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

fn is_known_provider(provider: &str) -> bool {
    matches!(
        provider,
        "glm" | "zhipu" | "bigmodel" | "deepseek" | "custom"
    )
}

/// 读配置。返回 None 表示不启用（生产路径统一走 `choose`，此处仅测试调用）。
#[cfg(test)]
pub fn load(dirs: &AppDirs) -> io::Result<Option<Llm>> {
    match read_optional(dirs)? {
        Some(config) => resolve(
            config,
            env_key,
            &display_path(&dirs.config_dir().join("llm.toml")),
        ),
        None => Ok(from_env(env_key)),
    }
}

/// 解析错误的一句话：行列加原因，不带出错那一行的原文。
/// 这条消息会进实例日志。toml 的 Display 会把出错的整行抄进消息，api_key 那一行写了重复键或漏了引号时，
/// key 就跟着进了日志。
fn toml_brief(error: &toml::de::Error, text: &str) -> String {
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
fn key_at<'a>(text: &'a str, span: &Range<usize>) -> Option<&'a str> {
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
fn scrub_key(message: &str, text: &str) -> String {
    text.lines()
        .filter_map(strip_api_key_lhs)
        .map(extract_raw_key)
        .filter(|value| value.len() >= 4)
        .fold(message.to_string(), |message, value| {
            message.replace(value, "<key>")
        })
}

/// 按配置文件定用哪家。`key_of` 查环境里的 key，测试传自己的。
fn resolve(
    config: LlmConfig,
    key_of: impl Fn(&str) -> Option<String>,
    source: &str,
) -> io::Result<Option<Llm>> {
    if config.enabled == Some(false) {
        return Ok(None);
    }
    let provider = config.provider.trim().to_ascii_lowercase();
    // 先认服务商再找 key。反过来会报“环境变量 API_KEY 也没有”，把人引去改环境变量。
    if provider.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "llm.toml 没写 provider，可用 deepseek、glm、custom",
        ));
    }
    if !is_known_provider(&provider) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("不认识的服务商 {provider}，可用 deepseek、glm、custom"),
        ));
    }
    let key = non_empty(config.api_key)
        .or_else(|| key_of(&provider))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "llm.toml 没给 api_key，环境变量 {} 也没有",
                    env_key_name(&provider)
                ),
            )
        })?;
    let model = non_empty(config.model);
    let base = non_empty(config.base_url);
    let mut resolved = if provider == "custom" {
        let missing = |what: &str| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("provider = \"custom\" 时要写 {what}"),
            )
        };
        Provider {
            name: "custom".into(),
            base_url: parse_base_url(base.as_deref().ok_or_else(|| missing("base_url"))?)
                .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?,
            api_key: key.clone(),
            model: model.clone().ok_or_else(|| missing("model"))?,
            extra: serde_json::Map::new(),
        }
    } else {
        Provider::preset(&provider, &key)
            .ok_or_else(|| io::Error::other(format!("未找到内置服务商预设：{provider}")))?
    };
    if let Some(model) = model {
        resolved.model = model;
    }
    if let Some(base) = base {
        // 地址哪里不对在这里就说清楚。留到请求时才报，日志里只有一句看不出原因的网络错误。
        // 明文的 http:// 是允许的，自建的本地兼容服务常是它。
        resolved.base_url = parse_base_url(&base)
            .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    }
    Ok(Some(Llm {
        provider: resolved,
        source: source.to_string(),
    }))
}

/// 大模型启不启用，没启用是哪一种。没配与配置里关掉对用户是两回事，`llm ping` 得说准。
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Ready(Llm),
    /// `llm.toml` 里写了 `enabled = false`。
    Disabled,
    /// 没写配置，环境里也没有 key。
    Missing,
}

/// 读配置并分清没启用的原因。
pub fn choose(dirs: &AppDirs) -> io::Result<Choice> {
    match read_optional(dirs)? {
        Some(config) if config.enabled == Some(false) => Ok(Choice::Disabled),
        Some(config) => match resolve(
            config,
            env_key,
            &display_path(&dirs.config_dir().join("llm.toml")),
        )? {
            Some(llm) => Ok(Choice::Ready(llm)),
            None => Ok(Choice::Disabled),
        },
        None => Ok(match from_env(env_key) {
            Some(llm) => Choice::Ready(llm),
            None => Choice::Missing,
        }),
    }
}

/// 读取原始 `llm.toml`（文件不存在时返回空默认值，供设置面板与命令行回显）。
pub fn load_raw(dirs: &AppDirs) -> io::Result<LlmConfig> {
    Ok(read_optional(dirs)?.unwrap_or_default())
}

/// 是否已配置过密钥（文件或对应服务商的环境变量中有非空密钥）。
pub fn has_configured_key(raw: &LlmConfig) -> bool {
    if non_empty(raw.api_key.clone()).is_some() {
        return true;
    }
    let provider = raw.provider.trim().to_ascii_lowercase();
    if provider.is_empty() {
        env_key("deepseek").is_some() || env_key("glm").is_some()
    } else {
        env_key(&provider).is_some()
    }
}

/// 校验并原子保存 `llm.toml`。
/// `keep_existing_key` 为真且新配置未给密钥时，自动沿用原文件里的 `api_key`。
pub fn save(dirs: &AppDirs, input: &LlmConfig, keep_existing_key: bool) -> io::Result<()> {
    let mut next = input.clone();
    let provider = next.provider.trim().to_ascii_lowercase();
    if !provider.is_empty() {
        if !is_known_provider(&provider) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("不认识的服务商 {provider}，可用 deepseek、glm、custom"),
            ));
        }
        next.provider = provider;
    } else if next.enabled != Some(false) {
        next.provider = "deepseek".to_string();
    }
    next.model = non_empty(next.model);
    next.base_url = match non_empty(next.base_url) {
        Some(base) => Some(
            parse_base_url(&base)
                .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?,
        ),
        None => None,
    };
    next.api_key = non_empty(next.api_key);
    if next.api_key.is_none() && keep_existing_key {
        let prev = load_raw(dirs)?;
        next.api_key = non_empty(prev.api_key);
    }
    std::fs::create_dir_all(dirs.config_dir())?;
    let path = dirs.config_dir().join("llm.toml");
    let body = toml::to_string_pretty(&next)
        .map_err(|e| io::Error::other(format!("序列化 llm.toml 失败：{e}")))?;
    crate::settings::atomic_write(&path, body.as_bytes())
}

/// 没有配置文件时：环境里有哪家的 key 就用哪家，DeepSeek 优先。
fn from_env(key_of: impl Fn(&str) -> Option<String>) -> Option<Llm> {
    ["deepseek", "glm"].into_iter().find_map(|name| {
        let key = key_of(name)?;
        Some(Llm {
            provider: Provider::preset(name, &key)?,
            source: format!("环境变量 {}", env_key_name(name)),
        })
    })
}

pub(super) fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn env_key_name(provider: &str) -> &'static str {
    match provider {
        "glm" | "zhipu" | "bigmodel" => "ZHIPU_API_KEY",
        "deepseek" => "DEEPSEEK_API_KEY",
        _ => "API_KEY",
    }
}

pub(super) fn env_key(provider: &str) -> Option<String> {
    non_empty(std::env::var(env_key_name(provider)).ok())
}

#[cfg(test)]
mod tests;
