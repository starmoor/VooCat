//! 平台抽象：内核、运行时与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod debug;
pub mod framing;
pub mod headless;
pub mod info;
pub mod onboard;
pub mod platform;
pub mod settings;
pub mod sound;
pub mod surface;
