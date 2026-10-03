//! 引擎内核：事件与效果模型、几何、姿态、动画、感知状态机、软件分类、世界状态机、时间、日志、目录约定。
//! 不碰 OS，headless 可测。所有会变的状态都在 `world::World` 里，单线程访问。

pub mod anim;
pub mod apps;
pub mod behavior;
pub mod effect;
pub mod event;
pub mod gaze;
pub mod geom;
pub mod logging;
pub mod mind;
pub mod onboard;
pub mod paths;
pub mod perceive;
pub mod pose;
pub mod rig;
pub mod stats;
pub mod time;
pub mod usage;
pub mod world;
