//! 子命令实现。每个命令一个文件，对外只有 `run`。
//! 子模块导航：压测 `bench`、控制注入 `control`、排障快照 `doctor`、多实例 `instance`、大模型 `llm`、mod 开关/管理/打包 `mod_switch`/`mods`/`pack`、提醒 `reminder`、出图 `render`、自检 `selftest`、设置 `settings`、使用统计 `usage`。

pub mod bench;
pub mod control;
#[allow(dead_code)] // cli.rs 接线留待下轮，本轮先行落地 doctor 模块与单测。
pub mod doctor;
pub mod instance;
pub mod llm;
pub mod mod_switch;
pub mod mods;
pub mod pack;
pub mod reminder;
pub mod render;
pub mod selftest;
pub mod settings;
pub mod usage;

/// 当前目标默认的平台实现。Windows 用真实现，其余目标退回 headless，保证命令行工具到处能编。
pub fn default_platform() -> Box<dyn whisker_platform::platform::Platform> {
    #[cfg(windows)]
    {
        Box::new(whisker_platform_win::WinPlatform)
    }
    #[cfg(not(windows))]
    {
        Box::new(whisker_platform::headless::HeadlessPlatform)
    }
}
