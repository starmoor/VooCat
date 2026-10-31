//! 大模型接入：OpenAI 兼容的 chat/completions，流式，带工具调用。预设 DeepSeek 与 GLM 两家。
//! 纯 Rust 的 HTTP 与 TLS，不拖 C 依赖。阻塞式，由调用方放到工作线程上跑。

pub mod client;
pub mod message;
pub mod provider;
pub mod sse;

pub use client::{ChatOutcome, Client, StreamEvent};
pub use message::{Message, Role, ToolCall, ToolDef};
pub use provider::{Provider, redact_url_for_display};
