//! 引擎内核：事件与效果模型、时间、日志、目录约定。不碰 OS，headless 可测。

pub mod effect;
pub mod event;
pub mod logging;
pub mod paths;
pub mod time;
