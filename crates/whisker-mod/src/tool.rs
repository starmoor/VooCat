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
    pub fn full_name(&self) -> String {
        format!("{}.{}", self.mod_id, self.spec.name)
    }
}

pub fn is_safe_tool_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 40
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
            "工具名只能是小写字母、数字与下划线，开头是字母：{name}"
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
    Ok(ToolSpec {
        name: name.to_string(),
        description,
        parameters,
    })
}
