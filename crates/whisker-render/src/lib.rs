//! 渲染：把姿态与文字画成预乘 RGBA 像素。纯计算，不碰 OS，headless 与各平台共用。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod bubble;
pub mod canvas;
pub mod cat;
pub mod frame;
pub mod look;
pub mod props;
pub mod scene;
pub mod sprite_pack;
pub mod stage_prop;
pub mod sticker;
pub mod text;
pub mod ui;

pub use bubble::{BubbleSkin, parse_bubble_skin};
pub use cat::{AccessoryKind, AccessorySet, AccessorySlot};
pub use frame::apply_moonlight_tint;
