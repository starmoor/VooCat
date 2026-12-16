//! 大模型可用列表查询与表单参数解析，供首次开箱与设置面板在后台线程复用。

use std::time::Duration;

use whisker_core::paths::AppDirs;
use whisker_llm::{
    Client, Provider,
    client::LlmError,
    provider::{DEEPSEEK_URL, GLM_URL, parse_base_url},
};

use super::{env_key, load_raw, non_empty};

/// 拉取模型列表时单次网络读超时；整体上限仍受 `Client` 内部 `quick_agent` 约束。
const MODELS_READ_TIMEOUT: Duration = Duration::from_secs(12);

fn canonical_provider(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "glm" | "zhipu" | "bigmodel" => "glm".to_string(),
        "" => "deepseek".to_string(),
        other => other.to_string(),
    }
}

fn preset_url(canon: &str) -> Option<&'static str> {
    match canon {
        "deepseek" => Some(DEEPSEEK_URL),
        "glm" => Some(GLM_URL),
        _ => None,
    }
}

fn normalized_url_key(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        match rest.find('/') {
            Some(idx) => format!(
                "{}://{}{}",
                scheme.to_ascii_lowercase(),
                rest[..idx].to_ascii_lowercase(),
                &rest[idx..]
            ),
            None => format!(
                "{}://{}",
                scheme.to_ascii_lowercase(),
                rest.to_ascii_lowercase()
            ),
        }
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// 按当前表单参数解析用于查询 `/models` 的 `Provider`。
/// 仅当传入 `dirs` 且表单密钥留空时，才会在「规范化服务商一致且目标地址一致」的前提下复用已保存密钥，
/// 避免切换服务商或改写自定义地址后把旧密钥发往新目标。
pub fn resolve_models_provider(
    dirs: Option<&AppDirs>,
    provider: &str,
    base_url: &str,
    api_key: &str,
) -> Result<Provider, String> {
    let canon = canonical_provider(provider);
    if !matches!(canon.as_str(), "deepseek" | "glm" | "custom") {
        return Err(format!(
            "不支持的服务商 {canon}，可用 deepseek、glm、custom"
        ));
    }
    let target_url = match non_empty(Some(base_url.to_string())) {
        Some(raw) => parse_base_url(&raw)
            .map_err(|_| "接口地址格式不对，请以 http:// 或 https:// 开头".to_string())?,
        None => preset_url(&canon)
            .map(str::to_string)
            .ok_or_else(|| "请先填写接口地址".to_string())?,
    };
    let key = if let Some(explicit) = non_empty(Some(api_key.to_string())) {
        explicit
    } else {
        let saved = dirs.and_then(|d| load_raw(d).ok()).and_then(|prev| {
            let prev_key = non_empty(prev.api_key)?;
            if prev.provider.trim().is_empty() {
                return None;
            }
            let prev_canon = canonical_provider(&prev.provider);
            if prev_canon != canon {
                return None;
            }
            let prev_url = match non_empty(prev.base_url) {
                Some(raw) => parse_base_url(&raw).ok()?,
                None => preset_url(&prev_canon)?.to_string(),
            };
            (normalized_url_key(&prev_url) == normalized_url_key(&target_url)).then_some(prev_key)
        });
        match saved {
            Some(key) => key,
            None => {
                let uses_official = preset_url(&canon)
                    .is_some_and(|u| normalized_url_key(u) == normalized_url_key(&target_url));
                if uses_official {
                    env_key(&canon).ok_or_else(|| "请先填写 API 密钥".to_string())?
                } else {
                    return Err("请先填写 API 密钥".to_string());
                }
            }
        }
    };
    if key.chars().any(|c| !c.is_ascii_graphic()) {
        return Err("API 密钥格式不对，请检查后重试".to_string());
    }
    if canon == "custom" {
        Ok(Provider {
            name: "custom".into(),
            base_url: target_url,
            api_key: key,
            model: String::new(),
            extra: serde_json::Map::new(),
        })
    } else {
        let mut resolved =
            Provider::preset(&canon, &key).ok_or_else(|| format!("不支持的服务商 {canon}"))?;
        resolved.base_url = target_url;
        Ok(resolved)
    }
}

/// 将 `whisker_llm::Client::list_models` 的错误转换成面向界面的简短中文提示。
pub fn format_list_models_error(err: &LlmError) -> String {
    match err {
        LlmError::Transport(msg) => {
            let lower = msg.to_ascii_lowercase();
            if lower.contains("timeout") || lower.contains("timed out") || msg.contains("超时") {
                "获取超时，请稍后重试或手动输入".to_string()
            } else {
                "网络异常，无法连接接口，请手动输入".to_string()
            }
        }
        LlmError::Status(401 | 403, _) => "密钥无效或无权限，请检查后重试".to_string(),
        LlmError::Status(404 | 405 | 501, _) => {
            "该服务商不支持获取模型列表，请手动输入".to_string()
        }
        LlmError::Status(429, _) => "请求过于频繁，请稍后重试".to_string(),
        LlmError::Status(code, _) => format!("获取失败（HTTP {code}），请手动输入"),
        LlmError::Invalid(_) => "返回格式无法解析，请手动输入".to_string(),
        LlmError::Stream(_) => "获取失败，请手动输入".to_string(),
    }
}

/// 阻塞拉取并整理模型 ID（去空白、排序、去重），需在后台线程调用。
pub fn fetch_models(provider: &Provider) -> Result<Vec<String>, String> {
    let client = Client::new(MODELS_READ_TIMEOUT).map_err(|e| format_list_models_error(&e))?;
    let raw = client
        .list_models(provider)
        .map_err(|e| format_list_models_error(&e))?;
    let mut models: Vec<String> = raw
        .into_iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    models.sort();
    models.dedup();
    Ok(models)
}

/// 解析表单参数并立即拉取模型列表，供设置面板后台线程回调调用。
pub fn fetch_models_for_query(
    dirs: Option<&AppDirs>,
    provider: &str,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<String>, String> {
    let resolved = resolve_models_provider(dirs, provider, base_url, api_key)?;
    fetch_models(&resolved)
}
