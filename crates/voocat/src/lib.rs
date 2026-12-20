//! VooCat 独立共享模块入口：对外暴露可被测试与后续模块直接复用的纯逻辑与后台拉取能力。
//! 子模块导航：实时天气同步 `weather_sync`。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod weather_sync;
