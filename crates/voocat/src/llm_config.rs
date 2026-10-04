//! 大模型配置：`<数据根>/config/llm.toml`。没写配置但环境里有 key 时按预设自动启用。
//! key 只留在内存与配置文件里，日志里永不出现。

use std::{io, ops::Range};

use serde::{Deserialize, Serialize};
use whisker_core::paths::{AppDirs, display_path};
use whisker_llm::{Provider, provider::parse_base_url};

/// `llm.toml` 的内容。字段不全时按预设补。
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LlmConfig {
    /// 写 false 就完全不调大模型，规则版兜底。不写当作 true。
    pub enabled: Option<bool>,
    /// `glm`、`deepseek` 或 `custom`。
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
            .field("base_url", &self.base_url)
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
    let name = line.split(['=', ' ', '\t']).next()?;
    (name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
    .then_some(name)
}

fn extract_raw_key(raw: &str) -> &str {
    let trimmed = raw.trim_start();
    let value = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split_once('"').map_or_else(
            || {
                rest.split(|c: char| c == '#' || c.is_whitespace())
                    .next()
                    .unwrap_or(rest)
            },
            |(quoted, _)| quoted,
        )
    } else if let Some(rest) = trimmed.strip_prefix('\'') {
        rest.split_once('\'').map_or_else(
            || {
                rest.split(|c: char| c == '#' || c.is_whitespace())
                    .next()
                    .unwrap_or(rest)
            },
            |(quoted, _)| quoted,
        )
    } else {
        trimmed
            .split(|c: char| c == '#' || c.is_whitespace())
            .next()
            .unwrap_or("")
    };
    value.trim()
}

/// 把文件里 `api_key = ...` 的值从消息里抹掉。短于四个字符的不抹：换成占位符会吃掉碰巧相同的字。
fn scrub_key(message: &str, text: &str) -> String {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("api_key"))
        .map(str::trim_start)
        .filter_map(|rest| rest.strip_prefix('='))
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
            "llm.toml 没写 provider，可用 glm、deepseek、custom",
        ));
    }
    if !is_known_provider(&provider) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("不认识的服务商 {provider}，可用 glm、deepseek、custom"),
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
        env_key("glm").is_some() || env_key("deepseek").is_some()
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
                format!("不认识的服务商 {provider}，可用 glm、deepseek、custom"),
            ));
        }
        next.provider = provider;
    } else if next.enabled != Some(false) {
        next.provider = "glm".to_string();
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

/// 没有配置文件时：环境里有哪家的 key 就用哪家，GLM 优先。
fn from_env(key_of: impl Fn(&str) -> Option<String>) -> Option<Llm> {
    ["glm", "deepseek"].into_iter().find_map(|name| {
        let key = key_of(name)?;
        Some(Llm {
            provider: Provider::preset(name, &key)?,
            source: format!("环境变量 {}", env_key_name(name)),
        })
    })
}

fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn env_key_name(provider: &str) -> &'static str {
    match provider {
        "glm" | "zhipu" | "bigmodel" => "ZHIPU_API_KEY",
        "deepseek" => "DEEPSEEK_API_KEY",
        _ => "API_KEY",
    }
}

fn env_key(provider: &str) -> Option<String> {
    non_empty(std::env::var(env_key_name(provider)).ok())
}

#[cfg(test)]
mod cases {
    use super::*;

    fn no_key(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn config_parses_with_defaults() {
        let config: LlmConfig = toml::from_str("provider = \"deepseek\"\n").unwrap();
        assert_eq!(config.provider, "deepseek");
        assert_eq!(config.enabled, None);
        assert!(config.model.is_none());
    }

    #[test]
    fn unknown_field_is_an_error_so_typos_do_not_hide() {
        assert!(toml::from_str::<LlmConfig>("provider = \"glm\"\nmodle = \"x\"").is_err());
    }

    #[test]
    fn parse_errors_do_not_echo_the_offending_line() {
        // 这条消息会进实例日志。toml 自己的 Display 带着出错整行的原文，那一行是 api_key 时 key 就跟着出去。
        let dup = "provider = \"glm\"\napi_key = \"sk-secret-0123456789\"\napi_key = \"sk-secret-0123456789\"\n";
        let error = toml::from_str::<LlmConfig>(dup).unwrap_err();
        assert!(
            error.to_string().contains("sk-secret"),
            "前提不成立：toml 的 Display 已经不带原文，这项防护可以撤"
        );
        let brief = toml_brief(&error, dup);
        assert!(!brief.contains("sk-secret"), "{brief}");
        assert!(brief.contains("api_key"), "要说清是哪个键出了问题：{brief}");
        // 漏了引号的 key 也一样，只报行列与原因。
        let bare = "provider = \"glm\"\napi_key = sk-secret-0123456789\n";
        let error = toml::from_str::<LlmConfig>(bare).unwrap_err();
        let brief = toml_brief(&error, bare);
        assert!(!brief.contains("sk-secret"), "{brief}");
        // 类型写错的 key：serde 的原因带着值，照样要抹掉。
        let numeric = "provider = \"glm\"\napi_key = 123456789012345\n";
        let error = toml::from_str::<LlmConfig>(numeric).unwrap_err();
        let brief = toml_brief(&error, numeric);
        assert!(!brief.contains("123456789012345"), "{brief}");
        // 行尾带注释时同样能正确截出并抹掉密钥（引号内外的注释均不受干扰）。
        let commented = "provider = \"glm\"\napi_key = 987654321098765 # note\n";
        let error = toml::from_str::<LlmConfig>(commented).unwrap_err();
        let brief = toml_brief(&error, commented);
        assert!(!brief.contains("987654321098765"), "{brief}");
        assert_eq!(
            scrub_key(
                "bad sk-in-quotes-123 and sk-single-456",
                "api_key = \"sk-in-quotes-123\" # my key\napi_key = 'sk-single-456' # other\n"
            ),
            "bad <key> and <key>"
        );
        // 字段写错时指出行号与字段名，改起来不用猜。
        let typo = "provider = \"glm\"\nmodle = \"x\"\n";
        let error = toml::from_str::<LlmConfig>(typo).unwrap_err();
        let brief = toml_brief(&error, typo);
        assert!(
            brief.contains("modle") && brief.contains("第 2 行"),
            "{brief}"
        );
        // 走一遍 load：实例日志里记的就是它交出来的这句。
        let dir = std::env::temp_dir().join(format!("voocat-llm-leak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir.clone() };
        std::fs::create_dir_all(dirs.config_dir()).unwrap();
        std::fs::write(dirs.config_dir().join("llm.toml"), dup).unwrap();
        let err = load(&dirs).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(!err.to_string().contains("sk-secret"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_wins_even_without_a_key() {
        let config: LlmConfig = toml::from_str("enabled = false\n").unwrap();
        assert_eq!(resolve(config, no_key, "llm.toml").unwrap(), None);
    }

    #[test]
    fn unknown_provider_is_reported_before_the_missing_key() {
        let config: LlmConfig = toml::from_str("provider = \"openai\"\n").unwrap();
        let err = resolve(config, no_key, "llm.toml").unwrap_err();
        assert!(err.to_string().contains("不认识的服务商 openai"));
    }

    #[test]
    fn missing_key_names_the_environment_variable() {
        let config: LlmConfig = toml::from_str("provider = \"deepseek\"\n").unwrap();
        let err = resolve(config, no_key, "llm.toml").unwrap_err();
        assert!(err.to_string().contains("DEEPSEEK_API_KEY"), "{err}");
    }

    #[test]
    fn key_comes_from_the_file_first_then_the_environment() {
        let config: LlmConfig =
            toml::from_str("provider = \"GLM\"\napi_key = \" file-key \"\n").unwrap();
        let llm = resolve(
            config,
            |_| panic!("文件里有 key 就不该去找环境变量"),
            "llm.toml",
        )
        .unwrap()
        .unwrap();
        assert_eq!(llm.provider.api_key, "file-key");
        assert_eq!(llm.provider.model, whisker_llm::provider::GLM_DEFAULT_MODEL);
        assert_eq!(llm.source, "llm.toml");

        let config: LlmConfig = toml::from_str("provider = \"glm\"\n").unwrap();
        let llm = resolve(
            config,
            |name| (name == "glm").then(|| "env-key".to_string()),
            "llm.toml",
        )
        .unwrap()
        .unwrap();
        assert_eq!(llm.provider.api_key, "env-key");
        // 文件里写空 key 等于没写。
        let config: LlmConfig = toml::from_str("provider = \"glm\"\napi_key = \"  \"\n").unwrap();
        let llm = resolve(config, |_| Some("env-key".to_string()), "llm.toml")
            .unwrap()
            .unwrap();
        assert_eq!(llm.provider.api_key, "env-key");
    }

    #[test]
    fn model_and_base_url_override_the_preset() {
        let config: LlmConfig = toml::from_str(
            "provider = \"deepseek\"\napi_key = \"k\"\nmodel = \"deepseek-chat\"\nbase_url = \"https://example.com/v1/\"\n",
        )
        .unwrap();
        let llm = resolve(config, no_key, "llm.toml").unwrap().unwrap();
        assert_eq!(llm.provider.model, "deepseek-chat");
        assert_eq!(llm.provider.base_url, "https://example.com/v1");
        // 地址写错的每一种都在这里拦下，并说清是哪里不对，不留到请求时才报一句看不懂的网络错误。
        for (base, expected) in [
            ("example.com", "开头"),
            ("https://exa mple.com", "空白"),
            ("https:///v1", "主机名"),
            ("https://example.com/v1?key=1", "?"),
            ("https://例.com", "主机名里有"),
        ] {
            let config: LlmConfig = toml::from_str(&format!(
                "provider = \"deepseek\"\napi_key = \"k\"\nbase_url = \"{base}\"\n"
            ))
            .unwrap();
            let err = resolve(config, no_key, "llm.toml").unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(err.to_string().contains(expected), "{base} -> {err}");
        }
        // 自建的本地明文服务可以，大小写与末尾斜杠都规范掉。
        let config: LlmConfig = toml::from_str(
            "provider = \"deepseek\"\napi_key = \"k\"\nbase_url = \" HTTP://127.0.0.1:8000/v1/ \"\n",
        )
        .unwrap();
        let llm = resolve(config, no_key, "llm.toml").unwrap().unwrap();
        assert_eq!(llm.provider.base_url, "http://127.0.0.1:8000/v1");
    }

    #[test]
    fn the_file_wins_over_the_environment() {
        // 文件里明写了 enabled = false，环境里就算有 key 也不用。
        let config: LlmConfig = toml::from_str("enabled = false\n").unwrap();
        assert_eq!(
            resolve(config, |_| panic!("关掉了就不该去看环境变量"), "llm.toml").unwrap(),
            None
        );
        // 没写 provider 就直说没写，不是“不认识的服务商”后面空着。
        let config: LlmConfig = toml::from_str("api_key = \"k\"\n").unwrap();
        let err = resolve(config, no_key, "llm.toml").unwrap_err();
        assert!(err.to_string().contains("没写 provider"), "{err}");
    }

    #[test]
    fn debug_output_never_shows_the_key() {
        let config: LlmConfig =
            toml::from_str("provider = \"glm\"\napi_key = \"sk-secret-123456\"\n").unwrap();
        let text = format!("{config:?}");
        assert!(text.contains("glm"), "{text}");
        assert!(!text.contains("sk-secret"), "{text}");
        let plain: LlmConfig = toml::from_str("provider = \"glm\"\n").unwrap();
        assert!(format!("{plain:?}").contains("api_key: None"));
    }

    #[test]
    fn choose_tells_disabled_apart_from_missing() {
        let dir = std::env::temp_dir().join(format!("voocat-llm-choose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir.clone() };
        std::fs::create_dir_all(dirs.config_dir()).unwrap();
        // 什么都没写。环境里有没有 key 不归测试管，所以这里只验不报错。
        assert!(choose(&dirs).is_ok());
        // 配置文件明说关掉，就算环境里有 key 也不启用。
        std::fs::write(dirs.config_dir().join("llm.toml"), "enabled = false\n").unwrap();
        assert_eq!(choose(&dirs).unwrap(), Choice::Disabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn environment_alone_enables_glm_first() {
        let llm = from_env(|name| (name == "deepseek").then(|| "k".to_string())).unwrap();
        assert_eq!(llm.provider.name, "deepseek");
        assert!(llm.source.contains("DEEPSEEK_API_KEY"));
        assert!(from_env(no_key).is_none());
        // 两家都有 key 时用 GLM。
        let llm = from_env(|_| Some("k".to_string())).unwrap();
        assert_eq!(llm.provider.name, "glm");
    }
}
