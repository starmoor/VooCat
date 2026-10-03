//! 引擎内核：事件/效果、几何、姿态、2D 骨骼、动画、行为、注视、开箱、数值、心思、感知、软件分类、世界状态机与基础约定。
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
