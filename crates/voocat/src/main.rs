//! 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。
//! 子模块导航：内置 mod `builtin`、命令行解析 `cli`、子命令 `commands`、崩溃清理 `crash`、数据目录迁移与指针 `data_dir`、多实例 `instances`、大模型配置与失败 `llm_config`/`llm_fail`、开箱逻辑 `onboard`、PNG 输出 `pngutil`、实例档案 `profile`、定时提醒 `reminders`、事件回放 `replay`、运行时主循环 `runtime`、应用设置 `settings`、使用记录 `usage_log`、使用回顾 `usage_summary`。

mod builtin;
mod cli;
mod commands;
mod crash;
mod data_dir;
mod instances;
mod llm_config;
mod llm_fail;
mod onboard;
mod pngutil;
mod profile;
mod reminders;
mod replay;
mod runtime;
mod settings;
mod usage_log;
mod usage_summary;

fn main() {
    if let Ok(dirs) = whisker_core::paths::AppDirs::detect() {
        crash::install_panic_hook(dirs.home.join("logs"));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match cli::dispatch(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("voocat: {message}");
            2
        }
    };
    std::process::exit(code);
}
