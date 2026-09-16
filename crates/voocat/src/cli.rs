//! 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。
//! 退出码约定：0 成功，1 运行失败，2 用法错误，3 同 id 实例已在运行，4 找不到运行中的实例。

use std::{io, time::Duration};

use crate::{
    commands,
    runtime::{self, RunOptions},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const USAGE: &str = "\
voocat - 会感知、有记忆、可扩展的桌面宠物

用法: voocat <命令> [选项]

命令:
  run                 跑一个宠物实例
  status              查询运行中的实例
  stop                让运行中的实例退出
  shot                让实例截一张自己周围的屏幕并存成 PNG
  frame               让实例把自己窗口合成后的样子存成 PNG
  sim-cursor          测试用：注入光标位置，--x --y [--secs]
  sim-drag            测试用：模拟一次左键拖动，--dx --dy
  sim-release         测试用：撤销光标注入
  render              headless 把猫画成 PNG，用来验渲染
  selftest            headless 自检，不建窗口
  version             打印版本
  help                显示本帮助

run 选项:
  --id <name>         实例 id，默认 cat-1，只允许小写字母、数字与连字符
  --scale <float>     缩放，默认跟显示器 DPI
  --x <int> --y <int> 初始位置，默认主屏右下角
  --duration <secs>   跑够这么多秒自动退出，测试用
  --headless          不建窗口，只跑内核与渲染

通用选项:
  --json              机器可读输出，stdout 只有一行 JSON
";

/// 解析后的命令行选项。`--key value` 是带值的，`--flag` 是开关，不认识的选项直接报用法错误。
pub struct Opts {
    values: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Opts {
    pub fn parse(args: &[&str], allowed: &[&str]) -> Result<Opts, String> {
        let mut values = Vec::new();
        let mut flags = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let arg = args[i];
            let Some(name) = arg.strip_prefix("--") else {
                return Err(format!("多余的位置参数 {arg}"));
            };
            if !allowed.contains(&name) {
                let list: Vec<String> = allowed.iter().map(|a| format!("--{a}")).collect();
                return Err(format!("未知选项 {arg}，可用：{}", list.join(" ")));
            }
            // 紧跟的下一个参数只要不是另一个选项，就当成它的值。负数不算选项。
            let next = args.get(i + 1).copied().filter(|n| !n.starts_with("--"));
            match next {
                Some(value) => {
                    values.push((name.to_string(), value.to_string()));
                    i += 2;
                }
                None => {
                    flags.push(name.to_string());
                    i += 1;
                }
            }
        }
        Ok(Opts { values, flags })
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    /// 带值的数值选项，解析不了就报用法错误。
    pub fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(raw) => raw
                .parse::<T>()
                .map(Some)
                .map_err(|_| format!("--{name} 的值不对：{raw}")),
        }
    }
}

fn run_options(opts: &Opts) -> Result<RunOptions, String> {
    let x: Option<i32> = opts.number("x")?;
    let y: Option<i32> = opts.number("y")?;
    Ok(RunOptions {
        id: opts.get("id").unwrap_or("cat-1").to_string(),
        scale: opts.number("scale")?,
        pos: x.zip(y),
        duration: opts
            .number::<f64>("duration")?
            .map(|s| Duration::from_secs_f64(s.max(0.0))),
        headless: opts.has("headless"),
    })
}

/// 各命令的 io::Error 统一转成给命令行看的一句话。
type Command = fn(&Opts, bool) -> io::Result<i32>;

fn run_command(command: Command, opts: &Opts, json: bool) -> Result<i32, String> {
    command(opts, json).map_err(|e| e.to_string())
}

pub fn dispatch(args: &[String]) -> Result<i32, String> {
    let mut json = false;
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| {
            if *a == "--json" {
                json = true;
                false
            } else {
                true
            }
        })
        .collect();
    let tail: Vec<&str> = rest.iter().skip(1).copied().collect();
    match rest.first().copied() {
        None | Some("help") | Some("-h") | Some("--help") => {
            print!("{USAGE}");
            Ok(0)
        }
        Some("version") | Some("--version") => {
            if json {
                println!("{{\"name\":\"voocat\",\"version\":\"{VERSION}\"}}");
            } else {
                println!("voocat {VERSION}");
            }
            Ok(0)
        }
        Some("selftest") => commands::selftest::run(json).map_err(|e| format!("selftest: {e}")),
        Some("render") => run_command(
            commands::render::run,
            &Opts::parse(&tail, &["out", "scale", "pose"])?,
            json,
        ),
        Some("run") => runtime::run(run_options(&Opts::parse(
            &tail,
            &["id", "scale", "x", "y", "duration", "headless"],
        )?)?)
        .map_err(|e| format!("run: {e}")),
        Some("status") => run_command(
            commands::control::status,
            &Opts::parse(&tail, &["id"])?,
            json,
        ),
        Some("stop") => run_command(commands::control::stop, &Opts::parse(&tail, &["id"])?, json),
        Some("sim-cursor") => run_command(
            commands::control::sim_cursor,
            &Opts::parse(&tail, &["id", "x", "y", "secs"])?,
            json,
        ),
        Some("sim-drag") => run_command(
            commands::control::sim_drag,
            &Opts::parse(&tail, &["id", "dx", "dy"])?,
            json,
        ),
        Some("sim-release") => run_command(
            commands::control::sim_release,
            &Opts::parse(&tail, &["id"])?,
            json,
        ),
        Some("frame") => run_command(
            commands::control::frame,
            &Opts::parse(&tail, &["id", "out"])?,
            json,
        ),
        Some("shot") => run_command(
            commands::control::shot,
            &Opts::parse(&tail, &["id", "out", "padding"])?,
            json,
        ),
        Some(other) => Err(format!("未知命令 {other}，见 voocat help")),
    }
}
