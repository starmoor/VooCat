//! 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。

mod builtin;
mod cli;
mod commands;
mod crash;
mod instances;
mod llm_config;
mod llm_fail;
mod onboard;
mod pngutil;
mod profile;
mod reminders;
mod runtime;
mod settings;
mod usage_log;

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
