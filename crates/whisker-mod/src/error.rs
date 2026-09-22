//! mod 侧的错误：哪个 mod、出了什么事。装不上与跑出错分开，前者整个 mod 不加载。

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModError {
    /// 清单或入口脚本有问题，mod 装不上。
    Config(String),
    /// 回调出错：Lua 报错、预算用完、越权。mod 留着，记一笔。
    Runtime { mod_id: String, message: String },
    /// 要调的工具或钩子没有这个 mod登记过。
    Unknown { mod_id: String, what: String },
    /// mod 连续出错被停用了，它的工具调不到，要等重载。
    Disabled { mod_id: String, reason: String },
}

impl ModError {
    pub fn config(message: impl Into<String>) -> ModError {
        ModError::Config(message.into())
    }

    pub fn runtime(mod_id: &str, message: impl AsRef<str>) -> ModError {
        ModError::Runtime {
            mod_id: mod_id.to_string(),
            message: message.as_ref().to_string(),
        }
    }

    pub fn unknown(mod_id: &str, what: impl Into<String>) -> ModError {
        ModError::Unknown {
            mod_id: mod_id.to_string(),
            what: what.into(),
        }
    }

    pub fn disabled(mod_id: &str, reason: impl Into<String>) -> ModError {
        ModError::Disabled {
            mod_id: mod_id.to_string(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ModError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModError::Config(message) => write!(f, "{message}"),
            ModError::Runtime { mod_id, message } => write!(f, "mod {mod_id}：{message}"),
            ModError::Unknown { mod_id, what } => {
                write!(f, "mod {mod_id} 没有登记 {what}")
            }
            ModError::Disabled { mod_id, reason } => write!(
                f,
                "mod {mod_id} 连续出错已停用，`voocat mod reload` 后恢复。停用前最后一次出错：{reason}"
            ),
        }
    }
}

impl std::error::Error for ModError {}
