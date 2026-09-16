//! 对话消息与工具定义。字段名与 OpenAI 的格式一致，序列化后直接进请求体。

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

/// 模型发起的一次工具调用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionCall,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    /// JSON 字符串，还没解析。
    pub arguments: String,
}

impl ToolCall {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        arguments: impl Into<String>,
    ) -> ToolCall {
        ToolCall {
            id: id.into(),
            kind: "function".into(),
            function: FunctionCall {
                name: name.into(),
                arguments: arguments.into(),
            },
        }
    }

    /// 把参数当成 JSON 对象解析。解析不了返回 None，调用方决定是重试还是报错。
    pub fn arguments_json(&self) -> Option<Value> {
        serde_json::from_str(&self.function.arguments).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// 回复工具结果时，对应的那次调用。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool_call_id: String,
}

impl Message {
    pub fn system(text: impl Into<String>) -> Message {
        Message {
            role: Role::System,
            content: text.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        }
    }

    pub fn user(text: impl Into<String>) -> Message {
        Message {
            role: Role::User,
            content: text.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        }
    }

    pub fn assistant(text: impl Into<String>) -> Message {
        Message {
            role: Role::Assistant,
            content: text.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        }
    }

    pub fn tool(call_id: impl Into<String>, result: impl Into<String>) -> Message {
        Message {
            role: Role::Tool,
            content: result.into(),
            tool_calls: Vec::new(),
            tool_call_id: call_id.into(),
        }
    }
}

/// 交给模型的工具。`parameters` 是 JSON Schema。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionDef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionDef {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Value>,
}

impl ToolDef {
    pub fn function(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: Value,
    ) -> ToolDef {
        ToolDef {
            kind: "function".into(),
            function: FunctionDef {
                name: name.into(),
                description: description.into(),
                parameters: Some(parameters),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_matches_openai() {
        let m = Message::tool("call_1", "{\"ok\":true}");
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"role":"tool","content":"{\"ok\":true}","tool_call_id":"call_1"})
        );
        let a = Message::assistant("");
        // 空内容不发出去，带工具调用的回复本来就没有正文。
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            serde_json::json!({"role":"assistant"})
        );
        let t = ToolDef::function("say", "说话", serde_json::json!({"type":"object"}));
        assert_eq!(
            serde_json::to_value(&t).unwrap(),
            serde_json::json!({"type":"function","function":{"name":"say","description":"说话","parameters":{"type":"object"}}})
        );
    }

    #[test]
    fn tool_call_arguments_parse() {
        let c = ToolCall::new("1", "f", "{\"a\":1}");
        assert_eq!(c.arguments_json(), Some(serde_json::json!({"a":1})));
        assert_eq!(ToolCall::new("1", "f", "not json").arguments_json(), None);
    }
}
