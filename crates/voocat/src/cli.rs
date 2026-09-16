//! 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。
//! 退出码约定：0 成功，1 运行失败，2 用法错误。

use crate::commands;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const USAGE: &str = "\
voocat - 会感知、有记忆、可扩展的桌面宠物

用法: voocat <命令> [选项]

命令:
  version              打印版本
  selftest             headless 自检，不建窗口
  help                 显示本帮助

选项:
  --json               机器可读输出
";

enum Command {
    Help,
    Version,
    Selftest,
}

pub fn dispatch(args: &[String]) -> Result<i32, String> {
    let mut json = false;
    let mut positional: Vec<&str> = Vec::new();
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            "--version" => positional.push("version"),
            "-h" | "--help" => positional.push("help"),
            other if other.starts_with('-') => {
                return Err(format!("未知选项 {other}，见 voocat help"));
            }
            other => positional.push(other),
        }
    }
    let command = match positional.first().copied() {
        None | Some("help") => Command::Help,
        Some("version") => Command::Version,
        Some("selftest") => Command::Selftest,
        Some(other) => return Err(format!("未知命令 {other}，见 voocat help")),
    };
    match command {
        Command::Help => {
            print!("{USAGE}");
            Ok(0)
        }
        Command::Version => {
            if json {
                println!("{{\"name\":\"voocat\",\"version\":\"{VERSION}\"}}");
            } else {
                println!("voocat {VERSION}");
            }
            Ok(0)
        }
        Command::Selftest => commands::selftest::run(json).map_err(|e| format!("selftest: {e}")),
    }
}
