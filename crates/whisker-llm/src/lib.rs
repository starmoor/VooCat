//! 大模型接入：支持 OpenAI 兼容与 Anthropic Messages 协议，流式，带工具调用；预设 DeepSeek 与 GLM 两家。
//! 纯 Rust 的 HTTP 与 TLS，不拖 C 依赖。阻塞式，由调用方放到工作线程上跑。
//! 子模块导航：客户端 `client`、消息结构 `message`、服务商配置 `provider`、流式解析 `sse`、token 用量 `usage`。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod client;
pub mod message;
pub mod provider;
pub mod sse;
pub mod usage;

pub use client::{ChatOutcome, Client, StreamEvent};
pub use message::{Message, Role, ToolCall, ToolDef};
pub use provider::{Provider, redact_url_for_display};
pub use usage::TokenUsage;
