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
  sim-say             测试用：让猫说一句话，--text [--ms]
  sim-action          测试用：喂食喝水玩耍摸头，--what eat|drink|play|snack|pet
  sim-focus           测试用：注入前台窗口，--exe --title [--secs 600]
  sim-idle            测试用：注入空闲时长，--ms [--secs]
  sim-session         测试用：注入锁屏等事件，--what lock|unlock|connect|disconnect|suspend|resume|boot [--ago-ms 毫秒]
  sim-clock           测试用：把时区偏移整个换成 --offset-secs 秒，28800 是北京时间 [--secs 600]
  sim-password        测试用：注入密码框焦点信号，on|off [--id 实例]
  sim-onboard         测试用：启动或跳转开箱幕次，[--act package|flee|calm|nameplate|call|settle] [--replay]
  sim-text            测试用：向第三幕铭牌注入输入，[--text 字] [--confirm] [--focus] [--skip]
  sim-call            测试用：向第四幕呼叫喵星注入提交，[--planet glm|deepseek|custom] [--key 密钥] [--base-url 地址] [--model 模型] [--keep] [--skip]
  sim-tool            测试用：调一个工具，走大模型调用的同一条路，--name 名 [--args JSON]，--id 选实例
  mod list            列出实例装了的 mod，没装上的附原因，--id 选实例
  mod reload          让实例重读 mods 目录，--id 选实例
  mod check <目录>    不起实例，把一个 mod 目录装一遍，报出它登记的工具、钩子与定时器
  mod import <zip>    装一个 mod 包，--force 换掉同 id 的旧版，装完让运行中的实例重载
  mod export <id>     把装着的 mod 打成 zip，--out 给路径，不给是当前目录下的 <id>.zip；已经有了要 --force 才盖
  mod disable <id>    停用一个 mod，内置的也行；实例在跑的话顺手重载
  mod enable <id>     恢复一个停用着的 mod
                      import、disable、enable 跟 list、reload 一样，实例用 --id 选，默认 cat-1
  usage               读某一天的使用记录汇总，--day 2026-12-15，默认今天
  llm ping            探活：读大模型配置，发一句最短的话
  chat                跟猫说一句话，--text 话；回答出现在猫的气泡与日志里
  reminder list       列出手动定时提醒
  reminder add        加一条：--text 话 --every 45m [--from 9:00 --to 18:00]
  reminder remove     删一条：--id 提醒编号，形如 r123
                      加完删完通知实例重读提醒，实例用 --instance 选，默认 cat-1
  settings show       查看当前音量、开机自启与大模型配置
  settings set        修改设置：--volume 0..100 --muted on|off --wander off|rare|normal --autostart on|off --llm-enabled on|off --provider glm|deepseek|custom --model 名 --base-url 地址 --api-key 密钥 [--id 实例]
  instance list       列出已知与运行中的宠物实例
  instance start      拉起新实例，不给 --id 时自动分配下一个 cat-N
  instance stop       停止指定实例：--id 实例名
  render              headless 把猫画成 PNG，用来验渲染；--pose 姿态名；--say 文字 画带气泡的整窗；
                      --prop package|tag|can|waves 画开箱道具，--frames 格数，--t 只画某一刻，--name 铭牌上刻的字
  selftest            headless 自检，不建窗口
  bench               headless 24 小时模拟稳定性压测与单帧渲染耗时剖析，--hours --frames --scale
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

/// 缩放上限。逻辑画布 192，16 倍是 3072 像素，再大单帧就上百 MB。
pub const MAX_SCALE: f32 = 16.0;
/// `--duration` 上限，秒。再大 `from_secs_f64` 会溢出。
const MAX_DURATION_SECS: f64 = 1.0e9;

/// 把选项解析一类的用法错误包成 io::Error，命令实现的退出码才会是 2 而不是 1。
pub fn usage(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// 运行失败的出口：`--json` 时 stdout 给一行 JSON，否则写 stderr。退出码是 1。
pub fn runtime_failure(error: &io::Error, json: bool) -> i32 {
    if json {
        println!(
            "{}",
            serde_json::json!({ "ok": false, "error": error.to_string() })
        );
    } else {
        eprintln!("voocat: {error}");
    }
    1
}

impl Opts {
    /// `options` 是带值的选项名，`flags` 是开关。带值选项后面必须紧跟一个不以 `--` 开头的值。
    pub fn parse(args: &[&str], options: &[&str], flags: &[&str]) -> Result<Opts, String> {
        let mut values = Vec::new();
        let mut switches = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let arg = args[i];
            let Some(name) = arg.strip_prefix("--") else {
                return Err(format!("多余的位置参数 {arg}"));
            };
            if flags.contains(&name) {
                switches.push(name.to_string());
                i += 1;
                continue;
            }
            if !options.contains(&name) {
                let list: Vec<String> = options
                    .iter()
                    .chain(flags)
                    .map(|a| format!("--{a}"))
                    .collect();
                return Err(format!("未知选项 {arg}，可用：{}", list.join(" ")));
            }
            // 负数不算选项，可以是值。缺值就报错，不悄悄退回默认值。
            let value = args
                .get(i + 1)
                .copied()
                .filter(|n| !n.starts_with("--"))
                .ok_or_else(|| format!("--{name} 后面缺值"))?;
            values.push((name.to_string(), value.to_string()));
            i += 2;
        }
        Ok(Opts {
            values,
            flags: switches,
        })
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

    /// `--scale`：必须是正的有限数，且不超过 `MAX_SCALE`。NaN 或 0 会让头部位置算成 0。
    pub fn scale(&self) -> Result<Option<f32>, String> {
        match self.number::<f32>("scale")? {
            Some(s) if s.is_finite() && s > 0.0 && s <= MAX_SCALE => Ok(Some(s)),
            Some(_) => Err(format!(
                "--scale 要大于 0 且不超过 {MAX_SCALE}：{}",
                self.get("scale").unwrap_or("?")
            )),
            None => Ok(None),
        }
    }
}

fn run_options(opts: &Opts) -> Result<RunOptions, String> {
    let x: Option<i32> = opts.number("x")?;
    let y: Option<i32> = opts.number("y")?;
    // 位置的两个坐标要一起给。只给一个多半是漏了，不拿默认位置悄悄补另一个。
    let pos = match (x, y) {
        (Some(x), Some(y)) => Some((x, y)),
        (None, None) => None,
        _ => return Err("--x 与 --y 要一起给".into()),
    };
    let duration = match opts.number::<f64>("duration")? {
        None => None,
        // 负数当零。非有限或大到溢出的值报用法错误，from_secs_f64 遇到它们会 panic。
        Some(s) if !s.is_finite() || s > MAX_DURATION_SECS => {
            return Err(format!(
                "--duration 的值不对：{}",
                opts.get("duration").unwrap_or("?")
            ));
        }
        Some(s) => Some(Duration::from_secs_f64(s.max(0.0))),
    };
    Ok(RunOptions {
        id: opts.get("id").unwrap_or("cat-1").to_string(),
        scale: opts.scale()?,
        pos,
        duration,
        headless: opts.has("headless"),
    })
}

/// 子命令后面第 `index` 个位置参数。以 `--` 开头的是选项，不算。
fn positional<'a>(tail: &'a [&'a str], index: usize) -> Option<&'a str> {
    tail.get(index)
        .copied()
        .filter(|arg| !arg.starts_with("--"))
}

/// 各命令的 io::Error 统一转成退出码。用法错误上抛，main 记 2；其余是运行失败，记 1。
fn settle(result: io::Result<i32>, json: bool) -> Result<i32, String> {
    match result {
        Ok(code) => Ok(code),
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => Err(e.to_string()),
        Err(e) => Ok(runtime_failure(&e, json)),
    }
}

/// 各命令的 io::Error 统一转成给命令行看的一句话。
type Command = fn(&Opts, bool) -> io::Result<i32>;

fn run_command(command: Command, opts: &Opts, json: bool) -> Result<i32, String> {
    settle(command(opts, json), json)
}

/// `run` 的选项：id、缩放、位置、时长、headless。
const RUN_VALUES: &[&str] = &["id", "scale", "x", "y", "duration"];
const RUN_FLAGS: &[&str] = &["headless"];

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
        Some("reminder") => match tail.first().copied() {
            // --id 在这里是提醒编号，实例另用 --instance，别和 status、stop 那套混了。
            Some("list") => run_command(
                commands::reminder::list,
                &Opts::parse(&tail[1..], &[], &[])?,
                json,
            ),
            Some("add") => run_command(
                commands::reminder::add,
                &Opts::parse(
                    &tail[1..],
                    &["text", "every", "from", "to", "instance"],
                    &[],
                )?,
                json,
            ),
            Some("remove") => run_command(
                commands::reminder::remove,
                &Opts::parse(&tail[1..], &["id", "instance"], &[])?,
                json,
            ),
            _ => Err("用法：voocat reminder list | add --text 话 --every 45m [--from 9:00 --to 18:00] | remove --id 编号".into()),
        },
        Some("settings") => match tail.first().copied() {
            Some("show") => run_command(
                commands::settings::show,
                &Opts::parse(&tail[1..], &[], &[])?,
                json,
            ),
            Some("set") => run_command(
                commands::settings::set,
                &Opts::parse(
                    &tail[1..],
                    &[
                        "id",
                        "volume",
                        "muted",
                        "wander",
                        "autostart",
                        "llm-enabled",
                        "provider",
                        "model",
                        "base-url",
                        "api-key",
                    ],
                    &[],
                )?,
                json,
            ),
            _ => Err(
                "用法：voocat settings show | set [--volume 0..100] [--muted on|off] [--wander off|rare|normal] [--autostart on|off] [--llm-enabled on|off] [--provider glm|deepseek|custom] [--model 名] [--base-url 地址] [--api-key 密钥] [--id 实例]"
                    .into(),
            ),
        },
        Some("instance") => match tail.first().copied() {
            Some("list") => run_command(
                commands::instance::list,
                &Opts::parse(&tail[1..], &[], &[])?,
                json,
            ),
            Some("start") => run_command(
                commands::instance::start,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            Some("stop") => run_command(
                commands::instance::stop,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            _ => Err("用法：voocat instance list | start [--id 实例] | stop --id 实例".into()),
        },
        Some("llm") if tail.first() == Some(&"ping") => {
            // ping 不收选项，多出来的参数是用法错误，不能悄悄跑成功。
            Opts::parse(&tail[1..], &[], &[])?;
            settle(commands::llm::ping(json), json)
        }
        Some("llm") => Err("用法：voocat llm ping".into()),
        Some("mod") => match tail.first().copied() {
            Some("list") => run_command(commands::mods::list, &Opts::parse(&tail[1..], &["id"], &[])?, json),
            Some("reload") => run_command(
                commands::mods::reload,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            // 目录是位置参数，跟在 check 后面。
            Some("check") => {
                let dir = positional(&tail, 1);
                Opts::parse(tail.get(2..).unwrap_or(&[]), &[], &[])?;
                settle(commands::mods::check(dir, json), json)
            }
            // zip 文件与 id 是位置参数，跟在子命令后面。实例用 --id 选，与 list、reload 一致。
            Some("import") => {
                let zip = positional(&tail, 1);
                let opts = Opts::parse(tail.get(2..).unwrap_or(&[]), &["id"], &["force"])?;
                settle(commands::pack::import(zip, &opts, json), json)
            }
            Some("export") => {
                let id = positional(&tail, 1);
                let opts = Opts::parse(tail.get(2..).unwrap_or(&[]), &["out"], &["force"])?;
                settle(commands::pack::export(id, &opts, json), json)
            }
            Some("disable") => {
                let id = positional(&tail, 1);
                let opts = Opts::parse(tail.get(2..).unwrap_or(&[]), &["id"], &[])?;
                settle(commands::mod_switch::disable(id, &opts, json), json)
            }
            Some("enable") => {
                let id = positional(&tail, 1);
                let opts = Opts::parse(tail.get(2..).unwrap_or(&[]), &["id"], &[])?;
                settle(commands::mod_switch::enable(id, &opts, json), json)
            }
            _ => Err(
                "用法：voocat mod list | reload | check <目录> | import <zip> [--force] | export <id> [--out 路径] [--force] | disable <id> | enable <id>"
                    .into(),
            ),
        },
        Some("sim-tool") => run_command(
            commands::mods::sim_tool,
            &Opts::parse(&tail, &["id", "name", "args"], &[])?,
            json,
        ),
        Some("chat") => run_command(
            commands::llm::chat,
            &Opts::parse(&tail, &["id", "text"], &[])?,
            json,
        ),
        Some("usage") => run_command(
            commands::usage::run,
            &Opts::parse(&tail, &["day"], &[])?,
            json,
        ),
        Some("selftest") => {
            // selftest 不收选项，多出来的参数是用法错误，不能悄悄跑成功。
            Opts::parse(&tail, &[], &[])?;
            settle(commands::selftest::run(json), json)
        }
        Some("bench") => run_command(
            commands::bench::run,
            &Opts::parse(&tail, &["hours", "frames", "scale"], &[])?,
            json,
        ),
        Some("render") => run_command(
            commands::render::run,
            &Opts::parse(&tail, &["out", "scale", "pose", "say", "prop", "frames", "t", "name"], &[])?,
            json,
        ),
        Some("run") => {
            let code = settle(
                runtime::run(run_options(&Opts::parse(&tail, RUN_VALUES, RUN_FLAGS)?)?),
                json,
            )?;
            // --json 时 stdout 只有一行 JSON。同 id 的实例已在跑是 run 唯一没经 runtime_failure 的失败出口，
            // 退出码照给，再补这一行，调用方不用靠退出码猜原因。
            if json && code == runtime::EXIT_ALREADY_RUNNING {
                println!(
                    "{}",
                    serde_json::json!({"ok": false, "error": "同 id 的实例已在跑", "code": code})
                );
            }
            Ok(code)
        }
        Some("status") => run_command(
            commands::control::status,
            &Opts::parse(&tail, &["id"], &[])?,
            json,
        ),
        Some("stop") => run_command(
            commands::control::stop,
            &Opts::parse(&tail, &["id"], &[])?,
            json,
        ),
        Some("sim-cursor") => run_command(
            commands::control::sim_cursor,
            &Opts::parse(&tail, &["id", "x", "y", "secs"], &[])?,
            json,
        ),
        Some("sim-drag") => run_command(
            commands::control::sim_drag,
            &Opts::parse(&tail, &["id", "dx", "dy"], &[])?,
            json,
        ),
        Some("sim-focus") => run_command(
            commands::control::sim_focus,
            &Opts::parse(&tail, &["id", "exe", "title", "secs"], &[])?,
            json,
        ),
        Some("sim-idle") => run_command(
            commands::control::sim_idle,
            &Opts::parse(&tail, &["id", "ms", "secs"], &[])?,
            json,
        ),
        Some("sim-clock") => run_command(
            commands::control::sim_clock,
            &Opts::parse(&tail, &["id", "offset-secs", "secs"], &[])?,
            json,
        ),
        Some("sim-password") => {
            let state = positional(&tail, 0);
            let rest = if state.is_some() {
                tail.get(1..).unwrap_or(&[])
            } else {
                &tail[..]
            };
            let opts = Opts::parse(rest, &["id"], &[])?;
            settle(commands::control::sim_password(state, &opts, json), json)
        }
        Some("sim-session") => run_command(
            commands::control::sim_session,
            &Opts::parse(&tail, &["id", "what", "ago-ms"], &[])?,
            json,
        ),
        Some("sim-say") => run_command(
            commands::control::sim_say,
            &Opts::parse(&tail, &["id", "text", "ms"], &[])?,
            json,
        ),
        Some("sim-action") => run_command(
            commands::control::sim_action,
            &Opts::parse(&tail, &["id", "what"], &[])?,
            json,
        ),
        Some("sim-release") => run_command(
            commands::control::sim_release,
            &Opts::parse(&tail, &["id"], &[])?,
            json,
        ),
        Some("sim-onboard") => run_command(
            commands::control::sim_onboard,
            &Opts::parse(&tail, &["id", "act"], &["replay"])?,
            json,
        ),
        Some("sim-text") => run_command(
            commands::control::sim_text,
            &Opts::parse(&tail, &["id", "text"], &["confirm", "skip", "focus"])?,
            json,
        ),
        Some("sim-call") => run_command(
            commands::control::sim_call,
            &Opts::parse(
                &tail,
                &["id", "planet", "key", "base-url", "model"],
                &["keep", "skip"],
            )?,
            json,
        ),
        Some("frame") => run_command(
            commands::control::frame,
            &Opts::parse(&tail, &["id", "out"], &[])?,
            json,
        ),
        Some("shot") => run_command(
            commands::control::shot,
            &Opts::parse(&tail, &["id", "out", "padding"], &[])?,
            json,
        ),
        Some(other) => Err(format!("未知命令 {other}，见 voocat help")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_flags_and_errors() {
        let parse = |args: &[&str]| Opts::parse(args, &["id", "x", "y", "out"], &["headless"]);
        // 负数是值，不是选项。
        let o = parse(&["--x", "-5", "--y", "3"]).unwrap();
        assert_eq!(o.number::<i32>("x").unwrap(), Some(-5));
        assert!(parse(&["--headless"]).unwrap().has("headless"));
        // 带值选项缺值、撞上另一个选项，都报错，不悄悄退回默认值。
        assert!(parse(&["--out"]).is_err());
        assert!(parse(&["--out", "--id"]).is_err());
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["extra"]).is_err());
        // 重复给时以第一次为准。
        assert_eq!(
            parse(&["--id", "a", "--id", "b"]).unwrap().get("id"),
            Some("a")
        );
    }

    #[test]
    fn run_options_edges() {
        let parse = |args: &[&str]| Opts::parse(args, RUN_VALUES, RUN_FLAGS).unwrap();
        assert!(run_options(&parse(&["--x", "1"])).is_err());
        assert_eq!(
            run_options(&parse(&["--x", "1", "--y", "2"])).unwrap().pos,
            Some((1, 2))
        );
        assert_eq!(run_options(&parse(&[])).unwrap().pos, None);
        assert!(run_options(&parse(&["--duration", "inf"])).is_err());
        assert_eq!(
            run_options(&parse(&["--duration", "-3"])).unwrap().duration,
            Some(Duration::ZERO)
        );
        for bad in ["nan", "0", "-1", "17", "abc"] {
            assert!(run_options(&parse(&["--scale", bad])).is_err(), "{bad}");
        }
        assert_eq!(
            run_options(&parse(&["--scale", "1.5"])).unwrap().scale,
            Some(1.5)
        );
    }

    #[test]
    fn exit_codes_follow_the_contract() {
        // 用法错误上抛，main 记 2。
        assert!(dispatch(&["status".into(), "--nope".into()]).is_err());
        assert!(dispatch(&["status".into(), "--out".into()]).is_err());
        assert!(dispatch(&["run".into(), "--x".into(), "1".into()]).is_err());
        // 没有实例可问记 4。headless 平台与 Windows 一样报 NotFound。
        #[cfg(not(windows))]
        {
            assert_eq!(dispatch(&["status".into()]).unwrap(), 4);
            assert_eq!(dispatch(&["--json".into(), "status".into()]).unwrap(), 4);
        }
        // --json 放在子命令前后都认。
        assert_eq!(dispatch(&["version".into(), "--json".into()]).unwrap(), 0);
        // 数值选项写错、提醒的子命令与选项不对，都是用法错误，在连实例、动文件之前就报出来。
        let usage_errors: &[&[&str]] = &[
            &["sim-clock", "--offset-secs", "abc"],
            &["sim-clock", "--offset-secs", "1", "--secs", "x"],
            &["sim-password"],
            &["sim-password", "maybe"],
            &["sim-password", "--id", "cat-1"],
            &["sim-session", "--what", "lock", "--ago-ms", "-1"],
            &["reminder", "nope"],
            &["reminder", "list", "--instance", "cat-1"],
            &["reminder", "add", "--text", "hi"],
            &["reminder", "remove", "--id", "cat-1"],
            &["reminder", "remove"],
            // chat 缺话、空话，llm 只认 ping 且不收选项。
            &["chat"],
            &["chat", "--text", " \n "],
            &["chat", "--nope"],
            &["llm"],
            &["llm", "ping", "--nope"],
            &["settings"],
            &["settings", "nope"],
            &["settings", "show", "--nope"],
            &["settings", "set"],
            &["settings", "set", "--volume", "120"],
            &["settings", "set", "--muted", "maybe"],
            &["settings", "set", "--wander", "always"],
            &["instance"],
            &["instance", "nope"],
            &["instance", "stop"],
            &["instance", "start", "--id", ".."],
            &["bench", "--hours", "0"],
            &["bench", "--hours", "200"],
            &["bench", "--frames", "0"],
            &["bench", "--scale", "5"],
        ];
        // mod 的三个子命令：check 要给目录，list 与 reload 不收位置参数；sim-tool 要给名字。
        let mod_usage_errors: &[&[&str]] = &[
            &["mod"],
            &["mod", "nope"],
            &["mod", "check"],
            &["mod", "check", "--nope"],
            &["mod", "list", "extra"],
            &["mod", "import"],
            &["mod", "export"],
            &["mod", "export", ".."],
            &["mod", "import", "x.zip", "--nope"],
            &["mod", "disable"],
            &["mod", "enable", ".."],
            // mod 的子命令选实例只用 --id，与 status、mod list 一致。--instance 是提醒那边的叫法。
            &["mod", "import", "x.zip", "--instance", "cat-2"],
            &["mod", "disable", "x", "--instance", "cat-2"],
            &["mod", "enable", "x", "--instance", "cat-2"],
            &["sim-tool"],
            &["sim-tool", "--name", "x", "--args", "not json"],
            &["sim-tool", "--name", "x", "--args", "[1]"],
        ];
        for args in usage_errors.iter().chain(mod_usage_errors) {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            assert!(dispatch(&args).is_err(), "{args:?}");
        }
        // --instance 是实例，--id 是提醒编号，两边各认各的选项。
        let parse = |args: &[&str], options: &[&str]| Opts::parse(args, options, &[]).is_ok();
        assert!(parse(&["--instance", "cat-2"], &["id", "instance"]));
        assert!(parse(
            &["--instance", "cat-2"],
            &["text", "every", "from", "to", "instance"]
        ));
        assert!(!parse(
            &["--id", "r1"],
            &["text", "every", "from", "to", "instance"]
        ));
        assert!(!parse(&["--instance", "cat-2"], &["id"]));
    }
}
