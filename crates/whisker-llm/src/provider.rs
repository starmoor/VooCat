//! 服务商预设与配置。统一按 OpenAI 兼容格式说话，差别只在地址、模型与几个开关。

use serde::{Deserialize, Serialize};

/// DeepSeek 的 OpenAI 兼容地址。
pub const DEEPSEEK_URL: &str = "https://api.deepseek.com";
/// 智谱 GLM 的 OpenAI 兼容地址。
pub const GLM_URL: &str = "https://open.bigmodel.cn/api/paas/v4";

/// 两家预设的默认模型。2026-12-15 查自各家文档，模型迭代快，设置里可改。
pub const DEEPSEEK_DEFAULT_MODEL: &str = "deepseek-flash";
/// GLM 默认用旗舰，能力最全；想省额度可以换成免费的 `glm-4.7-flash`。
pub const GLM_DEFAULT_MODEL: &str = "glm-5.4";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    /// `deepseek`、`glm`，或用户自定义的名字。
    pub name: String,
    /// 不带末尾斜杠的基址。
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// 附加到请求体最外层的字段，比如 DeepSeek 的 `thinking`、GLM 的 `tool_stream`。
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl std::fmt::Debug for Provider {
    /// 手写 Debug 把 key 打码。配置对象顺手 `{:?}` 进日志，key 就跟着出去了。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Provider")
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("api_key", &"<隐去>")
            .field("model", &self.model)
            .field("extra", &self.extra)
            .finish()
    }
}

impl Provider {
    pub fn deepseek(api_key: impl Into<String>) -> Provider {
        Provider {
            name: "deepseek".into(),
            base_url: DEEPSEEK_URL.into(),
            api_key: api_key.into(),
            model: DEEPSEEK_DEFAULT_MODEL.into(),
            extra: serde_json::Map::new(),
        }
    }

    pub fn glm(api_key: impl Into<String>) -> Provider {
        let mut extra = serde_json::Map::new();
        // GLM 要显式打开，工具调用的参数才会随流下发。
        extra.insert("tool_stream".into(), serde_json::Value::Bool(true));
        Provider {
            name: "glm".into(),
            base_url: GLM_URL.into(),
            api_key: api_key.into(),
            model: GLM_DEFAULT_MODEL.into(),
            extra,
        }
    }

    /// 按名字取预设。名字不分大小写。
    pub fn preset(name: &str, api_key: &str) -> Option<Provider> {
        match name.trim().to_ascii_lowercase().as_str() {
            "deepseek" => Some(Provider::deepseek(api_key)),
            "glm" | "zhipu" | "bigmodel" => Some(Provider::glm(api_key)),
            _ => None,
        }
    }

    /// 基址补上路径。有的服务商地址自带 `/v1`，有的不带，两种写法都要能用。
    pub fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    pub fn chat_url(&self) -> String {
        self.endpoint("chat/completions")
    }

    pub fn models_url(&self) -> String {
        self.endpoint("models")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_handle_trailing_slashes() {
        let mut p = Provider::deepseek("k");
        assert_eq!(p.chat_url(), "https://api.deepseek.com/chat/completions");
        p.base_url = "https://example.com/v1/".into();
        assert_eq!(p.chat_url(), "https://example.com/v1/chat/completions");
        assert_eq!(p.models_url(), "https://example.com/v1/models");
    }

    #[test]
    fn debug_never_shows_the_key() {
        let p = Provider::glm("sk-secret-123");
        let text = format!("{p:?} {p:#?}");
        assert!(!text.contains("sk-secret"), "{text}");
        // 序列化是给配置落盘用的，key 要在。
        assert!(serde_json::to_string(&p).unwrap().contains("sk-secret-123"));
    }

    #[test]
    fn presets_by_name() {
        assert!(Provider::preset("DeepSeek", "k").unwrap().extra.is_empty());
        let glm = Provider::preset("GLM", "k").unwrap();
        assert_eq!(
            glm.extra.get("tool_stream"),
            Some(&serde_json::Value::Bool(true))
        );
        assert!(Provider::preset("nope", "k").is_none());
    }
}
