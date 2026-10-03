//! 子命令实现。每个命令一个文件，对外只有 `run`。

pub mod bench;
pub mod control;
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
