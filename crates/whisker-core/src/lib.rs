//! 引擎内核：事件与效果模型、几何、姿态、动画、世界状态机、时间、日志、目录约定。
//! 不碰 OS，headless 可测。所有会变的状态都在 `world::World` 里，单线程访问。

pub mod anim;
pub mod effect;
pub mod event;
pub mod geom;
pub mod logging;
pub mod paths;
pub mod pose;
pub mod time;
pub mod world;
