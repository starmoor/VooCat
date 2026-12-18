//! 引擎内核：事件/效果、几何、姿态、2D 骨骼、舞台道具、动画、行为、地形、注视、开箱、数值、情绪、心思、感知、软件分类、番茄钟、世界状态机与基础约定。
//! 不碰 OS，headless 可测。所有会变的状态都在 `world::World` 里，单线程访问。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod affect;
pub mod anim;
pub mod apps;
pub mod behavior;
pub mod depart;
pub mod effect;
pub mod event;
pub mod gaze;
pub mod geom;
pub mod logging;
pub mod mind;
pub mod onboard;
pub mod paths;
pub mod perceive;
pub mod pomodoro;
pub mod pose;
pub mod rig;
pub mod sound;
pub mod stage_prop;
pub mod stats;
pub mod terrain;
pub mod time;
pub mod usage;
pub mod world;

/// 轻量确定性 xorshift64 伪随机数步进器，供动画、行为与注视状态机共用。
pub(crate) fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// 严格落在 `[0, 1)` 内的 53 位精度均匀随机浮点数。
pub(crate) fn next_unit_f64(state: &mut u64) -> f64 {
    (xorshift64(state) >> 11) as f64 / (1u64 << 53) as f64
}
