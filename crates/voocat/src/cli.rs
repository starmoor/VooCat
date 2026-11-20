//! 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。
//! 退出码约定：0 成功，1 运行失败，2 用法错误，3 同 id 实例已在运行，4 找不到运行中的实例。
//! 子模块导航：帮助文案 `help`、选项解析 `opts`。

mod help;
mod opts;

use std::{io, time::Duration};

use crate::{
    commands,
    runtime::{self, RunOptions},
};

pub use help::USAGE;
pub use opts::Opts;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
                    &[
                        "text", "every", "from", "to", "daily", "in", "once", "instance",
                    ],
                    &[],
                )?,
                json,
            ),
            Some("remove") => run_command(
                commands::reminder::remove,
                &Opts::parse(&tail[1..], &["id", "instance"], &[])?,
                json,
            ),
            _ => Err(
                "用法：voocat reminder list | add --text 话 (--every 45m [--from 9:00 --to 18:00] | --daily 09:30 | --in 15m | --once 时间) [--instance 实例] | remove --id 编号"
                    .into(),
            ),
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
                        "window-terrain",
                        "dnd",
                        "gaze-mode",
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
                "用法：voocat settings show | set [--volume 0..100] [--muted on|off] [--wander off|rare|normal] [--window-terrain on|off] [--dnd on|off] [--gaze-mode action|cursor] [--autostart on|off] [--llm-enabled on|off] [--provider glm|deepseek|custom] [--model 名] [--base-url 地址] [--api-key 密钥] [--id 实例]"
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
            Some("init") => {
                let id = positional(&tail, 1);
                let rest = if id.is_some() { tail.get(2..).unwrap_or(&[]) } else { &tail[1..] };
                let opts = Opts::parse(rest, &["out", "name", "author"], &["force"])?;
                settle(commands::mods::init(id, &opts, json), json)
            }
            Some("schema") => run_command(
                commands::mods::schema,
                &Opts::parse(&tail[1..], &["out"], &[])?,
                json,
            ),
            Some("list") => run_command(commands::mods::list, &Opts::parse(&tail[1..], &["id"], &[])?, json),
            Some("reload") => run_command(
                commands::mods::reload,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            // 目录是位置参数，跟在 check 后面。
            Some("check") => {
                let dir = positional(&tail, 1);
                let opts = Opts::parse(tail.get(2..).unwrap_or(&[]), &[], &["smoke"])?;
                settle(commands::mods::check(dir, json, opts.has("smoke")), json)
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
                "用法：voocat mod init <id> | schema [--out 路径] | list | reload | check <目录> [--smoke] | import <zip> [--force] | export <id> [--out 路径] [--force] | disable <id> | enable <id>"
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
            &Opts::parse(&tail, &["day", "date", "days"], &["summary"])?,
            json,
        ),
        Some("doctor") => {
            let opts = Opts::parse(&tail, &["id", "out"], &[])?;
            settle(
                commands::doctor::run(json, opts.get("id"), opts.get("out"))
                    .map_err(io::Error::other),
                json,
            )
        }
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
            &Opts::parse(
                &tail,
                &[
                    "out",
                    "scale",
                    "pose",
                    "say",
                    "bubble-kind",
                    "prop",
                    "frames",
                    "t",
                    "name",
                    "occluder",
                    "peek-clip",
                    "breed",
                    "age-months",
                    "weight",
                ],
                &[],
            )?,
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
            &Opts::parse(&tail, &["id", "dx", "dy", "hold-ms"], &[])?,
            json,
        ),
        Some("sim-micro") => {
            let id = positional(&tail, 0);
            let rest = if id.is_some() { tail.get(1..).unwrap_or(&[]) } else { &tail[..] };
            let opts = Opts::parse(rest, &["id", "variant"], &[])?;
            settle(commands::control::sim_micro(id, &opts, json), json)
        }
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
        Some("sim-windows") => run_command(
            commands::control::sim_windows,
            &Opts::parse(&tail, &["id", "windows", "file"], &["clear"])?,
            json,
        ),
        Some("sim-jump") => run_command(
            commands::control::sim_jump,
            &Opts::parse(&tail, &["id", "target"], &[])?,
            json,
        ),
        Some("sim-session") => run_command(
            commands::control::sim_session,
            &Opts::parse(&tail, &["id", "what", "ago-ms"], &[])?,
            json,
        ),
        Some("sim-say") => run_command(
            commands::control::sim_say,
            &Opts::parse(&tail, &["id", "text", "ms", "kind"], &[])?,
            json,
        ),
        Some("say") => {
            let text = positional(&tail, 0);
            let rest = if text.is_some() {
                tail.get(1..).unwrap_or(&[])
            } else {
                &tail[..]
            };
            let opts = Opts::parse(rest, &["id", "text", "ms", "kind"], &[])?;
            settle(commands::control::say(text, &opts, json), json)
        },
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
        Some("dump-terrain") => run_command(
            commands::control::dump_terrain,
            &Opts::parse(&tail, &["id", "out", "from-file", "svg"], &[])?,
            json,
        ),
        Some("shot") => run_command(
            commands::control::shot,
            &Opts::parse(&tail, &["id", "out", "padding"], &[])?,
            json,
        ),
        Some("pomodoro") => match tail.first().copied() {
            Some("start") => run_command(
                commands::control::pomodoro_start,
                &Opts::parse(&tail[1..], &["id", "preset", "focus", "break"], &[])?,
                json,
            ),
            Some("pause") => run_command(
                commands::control::pomodoro_pause,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            Some("resume") => run_command(
                commands::control::pomodoro_resume,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            Some("skip") => run_command(
                commands::control::pomodoro_skip,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            Some("stop") => run_command(
                commands::control::pomodoro_stop,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            Some("status") => run_command(
                commands::control::pomodoro_status,
                &Opts::parse(&tail[1..], &["id"], &[])?,
                json,
            ),
            _ => Err(
                "用法：voocat pomodoro start [--preset 25/5|50/10 | --focus 分钟 --break 分钟] | pause | resume | skip | stop | status [--id 实例]"
                    .into(),
            ),
        },
        Some("replay") => {
            let file = positional(&tail, 0);
            let rest = if file.is_some() {
                tail.get(1..).unwrap_or(&[])
            } else {
                &tail[..]
            };
            let opts = Opts::parse(rest, &["sample", "steps"], &["no-check"])?;
            settle(crate::replay::cli_run(file, &opts, json), json)
        }
        Some(other) => Err(format!("未知命令 {other}，见 voocat help")),
    }
}

#[cfg(test)]
mod r21_tests;
#[cfg(test)]
mod tests;
