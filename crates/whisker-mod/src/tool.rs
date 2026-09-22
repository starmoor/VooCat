//! 工具：mod 登记给大模型用的能力。清单进大模型的工具表，调用回到 mod 的回调。

/// 一次回调里 `voocat.say` 这类意图的条数上限。循环里连着喊一百句不是本事。
pub const MAX_INTENTS_PER_CALL: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    /// mod 自己起的名字，只能是小写字母、数字与下划线。
    pub name: String,
    pub description: String,
    /// JSON Schema，形如 `{"type":"object","properties":{...}}`。
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    /// 提供它的 mod。
    pub mod_id: String,
    pub spec: ToolSpec,
}

impl Tool {
    /// 大模型看到的名字，带上 mod 前缀，不同 mod 的同名工具不打架。
    /// 前缀与工具名之间用两个下划线：OpenAI 兼容接口对函数名的通行校验是 `^[a-zA-Z0-9_-]{1,64}$`，
    /// 带点的名字可能让整条请求被拒。mod id 里没有下划线，工具名也不许以下划线开头，所以拆得回去。
    pub fn full_name(&self) -> String {
        format!("{}__{}", self.mod_id, self.spec.name)
    }
}

/// 工具名在整份工具表里的分隔符，见 [`Tool::full_name`]。
pub const NAME_SEPARATOR: &str = "__";

/// 工具的 `parameters` 写成 JSON 最多这么多字节。它整份进每次提问的工具表，十六个工具各带一份大的就能把请求撑爆。
pub const MAX_PARAMETERS_BYTES: usize = 8 * 1024;

/// 工具名最多这么长。加上最长的 mod id 32 与分隔符 2，整份名字不超过 64，是接口给函数名的上限。
pub const MAX_TOOL_NAME_LEN: usize = 29;

pub fn is_safe_tool_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_TOOL_NAME_LEN
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// `{"name": "x", "description": "d", "parameters": {...}}` 形状的表。`parameters` 可以省略。
pub fn spec_from_value(value: &serde_json::Value) -> Result<ToolSpec, String> {
    let name = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !is_safe_tool_name(name) {
        return Err(format!(
            "工具名只能是小写字母、数字与下划线，开头是字母，最多 {MAX_TOOL_NAME_LEN} 个字符：{name}"
        ));
    }
    let description = value
        .get("description")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if description.is_empty() || description.chars().count() > 300 {
        return Err("工具的 description 要有内容，最多 300 个字".into());
    }
    let parameters = match value.get("parameters") {
        None | Some(serde_json::Value::Null) => {
            serde_json::json!({"type": "object", "properties": {}})
        }
        Some(parameters) => parameters.clone(),
    };
    if !parameters.is_object() {
        return Err("工具的 parameters 要是一个对象，JSON Schema 的写法".into());
    }
    if serde_json::to_string(&parameters).map_or(true, |text| text.len() > MAX_PARAMETERS_BYTES) {
        return Err(format!(
            "工具的 parameters 太大，写成 JSON 最多 {MAX_PARAMETERS_BYTES} 字节"
        ));
    }
    Ok(ToolSpec {
        name: name.to_string(),
        description,
        parameters,
    })
}
