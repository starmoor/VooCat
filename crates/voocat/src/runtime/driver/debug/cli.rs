//! 调试窗口常用 CLI 快捷命令派发：内存态指令复用 `control::handle`，外部/IO 指令在后台线程异步执行。
//! 子模块导航：命令标签、参数构造与外部子进程执行 `process`。

use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
    thread,
};

use serde_json::{Value, json};
use whisker_core::paths::{AppDirs, is_safe_id};
use whisker_platform::debug::DebugCliCommand;

use super::{App, brain, control};

mod process;
pub(super) use process::build_cli_args;
use process::{format_svg_result, label_of, run_current_exe, run_current_exe_with_stdin};

/// 单条 CLI 输出回填到调试日志的最大字符数。
const MAX_LINE_CHARS: usize = 240;
/// 单次 CLI 执行最多追加的日志行数。
const MAX_LOG_LINES: usize = 12;
/// `sim-say` 输入为空时的默认测试句。
const DEFAULT_SIM_SAY: &str = "喵～调试测试句";
/// `sim-micro` 输入为空时的默认微动作 ID。
const DEFAULT_SIM_MICRO: &str = "ear_twitch";

struct CliDone {
    app_id: String,
    label: String,
    ok: bool,
    output: String,
}

static PENDING: OnceLock<Mutex<Vec<CliDone>>> = OnceLock::new();
static IN_FLIGHT: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

fn pending_queue() -> &'static Mutex<Vec<CliDone>> {
    PENDING.get_or_init(|| Mutex::new(Vec::new()))
}

fn in_flight_set() -> &'static Mutex<HashSet<(String, String)>> {
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

struct FlightGuard {
    key: (String, String),
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = in_flight_set().lock() {
            set.remove(&self.key);
        }
    }
}

fn push_output_lines(app: &mut App, label: &str, ok: bool, raw: &str) {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.is_empty() {
        let status = if ok { "完成" } else { "失败" };
        app.set_debug_feedback_tagged("cli", format!("{label}：{status}"));
        return;
    }
    let total = lines.len();
    for line in lines.iter().take(MAX_LOG_LINES) {
        let clean = brain::sanitize_log(app.brain.as_ref(), line, MAX_LINE_CHARS);
        app.push_debug_log("cli", &format!("{label} | {clean}"));
    }
    if total > MAX_LOG_LINES {
        app.push_debug_log(
            "cli",
            &format!("{label} | … 其余 {} 行已省略", total - MAX_LOG_LINES),
        );
    }
    let first = brain::sanitize_log(app.brain.as_ref(), lines[0], 96);
    let summary = if ok {
        format!("CLI 完成：{label} — {first}")
    } else {
        format!("CLI 失败：{label} — {first}")
    };
    app.debug_feedback_seq = app.debug_feedback_seq.saturating_add(1);
    app.debug_feedback = Some((app.debug_feedback_seq, summary));
}

fn handle_in_memory(app: &mut App, label: &str, payload: Value) {
    let reply = match control::parse(&payload.to_string()) {
        Ok(ctrl) => control::handle(app, ctrl),
        Err(msg) => control::error(&msg),
    };
    let ok = reply["ok"].as_bool() == Some(true);
    let text = if !ok {
        reply["error"].as_str().unwrap_or("执行失败").to_string()
    } else if label == "dump-terrain" {
        let count = reply["platforms"].as_array().map_or(0, Vec::len);
        let support = reply["support"].as_str().unwrap_or("-");
        let compact = reply.to_string();
        let preview = brain::sanitize_log(app.brain.as_ref(), &compact, 220);
        format!("共 {count} 个平台，支撑={support}\n{preview}")
    } else if label == "mod reload" {
        let reports = reply["reports"].as_array().map_or(0, Vec::len);
        let failed = reply["reports"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["ok"] != json!(true))
            .count();
        if failed == 0 {
            format!("已重载 {reports} 个 Mod")
        } else {
            format!("已重载 {reports} 个 Mod，其中 {failed} 个失败")
        }
    } else {
        let compact = reply.to_string();
        brain::sanitize_log(app.brain.as_ref(), &compact, MAX_LINE_CHARS)
    };
    push_output_lines(app, label, ok, &text);
}

fn spawn_async<F>(app: &mut App, label: &'static str, runner: F)
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let key = (app.id.clone(), label.to_string());
    let inserted = in_flight_set()
        .lock()
        .map(|mut set| set.insert(key.clone()))
        .unwrap_or(false);
    if !inserted {
        app.set_debug_feedback_tagged("cli", format!("{label} 正在后台执行，请稍候"));
        return;
    }
    app.set_debug_feedback_tagged("cli", format!("已在后台运行：{label}…"));
    let app_id = app.id.clone();
    let label_str = label.to_string();
    let spawned = thread::Builder::new()
        .name(format!("voocat-cli-{label}"))
        .spawn(move || {
            let _guard = FlightGuard { key };
            let (ok, output) = match runner() {
                Ok(text) => (true, text),
                Err(err) => (false, err),
            };
            if let Ok(mut q) = pending_queue().lock() {
                q.push(CliDone {
                    app_id,
                    label: label_str,
                    ok,
                    output,
                });
            }
        });
    if let Err(e) = spawned {
        if let Ok(mut set) = in_flight_set().lock() {
            set.remove(&(app.id.clone(), label.to_string()));
        }
        push_output_lines(app, label, false, &format!("创建后台线程失败：{e}"));
    }
}

/// 派发一条调试窗口 CLI 快捷命令（内存态直调，外部/IO 后台异步执行）。
pub(super) fn dispatch(app: &mut App, cmd: DebugCliCommand) {
    dispatch_inner(app, cmd, None);
}

#[cfg(test)]
type BoxedRunner = Box<dyn FnOnce(Vec<String>, AppDirs) -> Result<String, String> + Send + 'static>;

#[cfg(not(test))]
type BoxedRunner = fn(Vec<String>, AppDirs) -> Result<String, String>;

#[cfg(test)]
pub(super) fn dispatch_with_runner<F>(app: &mut App, cmd: DebugCliCommand, runner: F)
where
    F: FnOnce(Vec<String>, AppDirs) -> Result<String, String> + Send + 'static,
{
    dispatch_inner(app, cmd, Some(Box::new(runner)));
}

fn dispatch_dump_terrain_svg(
    app: &mut App,
    label: &'static str,
    custom_runner: Option<BoxedRunner>,
) {
    if !is_safe_id(&app.id) {
        push_output_lines(app, label, false, &format!("实例 ID 不合法：{}", app.id));
        return;
    }
    let mut reply = control::handle(app, control::Control::DumpTerrain);
    if reply["ok"].as_bool() != Some(true) {
        let err = reply["error"]
            .as_str()
            .unwrap_or("导出地形失败")
            .to_string();
        push_output_lines(app, label, false, &err);
        return;
    }
    if let Some(map) = reply.as_object_mut() {
        map.remove("ok");
    }
    let dirs = app.dirs.clone();
    let logs_dir = dirs.home.join("logs");
    let out_path = logs_dir.join(format!("terrain-{}.svg", app.id));
    let args = vec![
        "dump-terrain".into(),
        "--from-file".into(),
        "-".into(),
        "--svg".into(),
        out_path.to_string_lossy().into_owned(),
    ];
    let payload = reply.to_string();
    let display_out = whisker_core::paths::display_path(&out_path);
    if let Some(runner) = custom_runner {
        spawn_async(app, label, move || {
            format_svg_result(runner(args, dirs), &display_out)
        });
    } else {
        spawn_async(app, label, move || {
            format_svg_result(
                run_current_exe_with_stdin(&args, &dirs, Some((&logs_dir, &payload))),
                &display_out,
            )
        });
    }
}

fn dispatch_inner(app: &mut App, cmd: DebugCliCommand, custom_runner: Option<BoxedRunner>) {
    let label = label_of(&cmd);
    match &cmd {
        DebugCliCommand::DumpTerrain => {
            handle_in_memory(app, label, json!({"cmd": "dump-terrain"}));
        }
        DebugCliCommand::DumpTerrainSvg => {
            dispatch_dump_terrain_svg(app, label, custom_runner);
        }
        DebugCliCommand::SimSay { text, kind } => {
            let trimmed = text.trim();
            let chosen = if trimmed.is_empty() {
                DEFAULT_SIM_SAY
            } else {
                trimmed
            };
            let kind_trimmed = kind.trim();
            let chosen_kind = if kind_trimmed.is_empty() {
                "passive"
            } else {
                kind_trimmed
            };
            handle_in_memory(
                app,
                label,
                json!({"cmd": "sim-say", "text": chosen, "kind": chosen_kind}),
            );
        }
        DebugCliCommand::SimOnboardReplay => {
            handle_in_memory(app, label, json!({"cmd": "sim-onboard", "replay": true}));
        }
        DebugCliCommand::SimMicro { id } => {
            let trimmed = id.trim();
            let chosen = if trimmed.is_empty() {
                DEFAULT_SIM_MICRO
            } else {
                trimmed
            };
            handle_in_memory(app, label, json!({"cmd": "sim-micro", "id": chosen}));
        }
        DebugCliCommand::ModReload => {
            handle_in_memory(app, label, json!({"cmd": "mod-reload"}));
        }
        _ => match build_cli_args(&cmd, &app.id) {
            Ok(args) => {
                let dirs = app.dirs.clone();
                if let Some(runner) = custom_runner {
                    spawn_async(app, label, move || runner(args, dirs));
                } else {
                    spawn_async(app, label, move || run_current_exe(&args, &dirs));
                }
            }
            Err(err) => push_output_lines(app, label, false, &err),
        },
    }
}

/// 取走属于当前 `app.id` 的已完成异步 CLI 结果并写入调试日志与反馈条，返回是否有新结果。
pub(super) fn drain_results(app: &mut App) -> bool {
    let ready: Vec<CliDone> = match pending_queue().lock() {
        Ok(mut q) => {
            let mut mine = Vec::new();
            let mut i = 0;
            while i < q.len() {
                if q[i].app_id == app.id {
                    mine.push(q.remove(i));
                } else {
                    i += 1;
                }
            }
            mine
        }
        Err(_) => Vec::new(),
    };
    if ready.is_empty() {
        return false;
    }
    for done in ready {
        push_output_lines(app, &done.label, done.ok, &done.output);
    }
    true
}
