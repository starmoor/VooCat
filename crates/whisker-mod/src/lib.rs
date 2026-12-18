//! mod 宿主：在隔离的 Lua 沙箱中加载 `mod.toml` 与 `init.lua` 并收集意图。
//! 读取清单与脚本后，
//! 把它登记的工具、钩子、定时器记下来，回调交出的意图交给运行时去执行。
//! 不碰 OS，不认识内核与窗口：mod 想做什么只能说成意图，由运行时翻成 Event。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod api;
pub mod assets;
pub mod error;
pub mod host;
pub mod intent;
pub mod kv;
pub mod manifest;
pub mod pack;
pub mod pattern;
pub mod pattern_fns;
pub mod sandbox;
pub mod sprites;
pub mod tool;

#[cfg(test)]
mod testkit;

pub use api::{HostFns, PersonaExtra};
pub use error::ModError;
pub use host::{
    BundledMod, DISABLED_SUFFIX, MAX_MODS, MAX_POOLS_BYTES, MergedPools, ModHost, ModPools,
    ModReport, OrderCandidate, OrderIssue, OrderPlan, PoolEntry, PoolLine, PoolMode, ReasonPool,
    resolve_load_order,
};
pub use intent::{Action, Intent, SpeechKindTag, VALID_MICRO_IDS, normalize_micro_id};
pub use kv::{KvStore, MAX_KV_FILE_BYTES, MAX_KV_KEY_BYTES, MAX_KV_KEYS, MAX_KV_VALUE_BYTES};
pub use manifest::{Manifest, Permission};
pub use pack::{PackError, PackLimits};
pub use sprites::{
    MAX_SPRITE_FPS, MAX_SPRITE_FRAMES, MAX_SPRITE_PNG_BYTES, MAX_SPRITE_STRIPS,
    MAX_SPRITES_MANIFEST_BYTES, PNG_MAGIC, SpritePackSpec, SpriteStripSpec,
};
pub use tool::{NAME_SEPARATOR, Tool};
