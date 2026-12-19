//! 命令行分发的选项解析辅助、退出码收敛与子命令选项表定义。

use std::{io, time::Duration};

use crate::runtime::RunOptions;

use super::Opts;

/// `--duration` 上限，秒。再大 `from_secs_f64` 会溢出。
const MAX_DURATION_SECS: f64 = 1.0e9;

/// `run` 的选项：id、缩放、位置、时长、headless。
pub(super) const RUN_VALUES: &[&str] = &["id", "scale", "x", "y", "duration"];
pub(super) const RUN_FLAGS: &[&str] = &["headless"];
pub(super) const REMINDER_ADD_VALUES: &[&str] = &[
    "text", "every", "from", "to", "daily", "weekdays", "in", "once", "instance",
];
pub(super) const SETTINGS_SET_VALUES: &[&str] = &[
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
];
pub(super) const RENDER_VALUES: &[&str] = &[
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
    "accessory",
    "age-months",
    "weight",
];
pub(super) const SIM_CALL_VALUES: &[&str] = &["id", "planet", "key", "base-url", "model"];
pub(super) const SIM_CALL_FLAGS: &[&str] = &["keep", "skip"];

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

pub(super) fn run_options(opts: &Opts) -> Result<RunOptions, String> {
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
pub(super) fn positional<'a>(tail: &'a [&'a str], index: usize) -> Option<&'a str> {
    tail.get(index)
        .copied()
        .filter(|arg| !arg.starts_with("--"))
}

/// 各命令的 io::Error 统一转成退出码。用法错误上抛，main 记 2；其余是运行失败，记 1。
pub(super) fn settle(result: io::Result<i32>, json: bool) -> Result<i32, String> {
    match result {
        Ok(code) => Ok(code),
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => Err(e.to_string()),
        Err(e) => Ok(runtime_failure(&e, json)),
    }
}

/// 各命令的 io::Error 统一转成给命令行看的一句话。
pub(super) type Command = fn(&Opts, bool) -> io::Result<i32>;

pub(super) fn run_command(command: Command, opts: &Opts, json: bool) -> Result<i32, String> {
    settle(command(opts, json), json)
}
