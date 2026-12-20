//! status、stop、shot、frame、pomodoro 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。
//! 子模块导航：模拟注入与说话 `sim`、地形快照 `terrain`、地形诊断图 `terrain_svg`、番茄钟 `pomodoro`。

use std::{io, sync::mpsc, thread, time::Duration};

use serde_json::{Value, json};

use crate::cli::Opts;

mod pomodoro;
mod sim;
mod terrain;
mod terrain_svg;
pub use pomodoro::{
    pomodoro_pause, pomodoro_resume, pomodoro_skip, pomodoro_start, pomodoro_status, pomodoro_stop,
};
use sim::load_sim_windows_json;
#[cfg(test)]
use sim::read_bounded;
pub use sim::{
    say, sim_action, sim_breathe, sim_call, sim_clock, sim_cursor, sim_drag, sim_drink,
    sim_engagement, sim_env, sim_focus, sim_idle, sim_jump, sim_laser, sim_micro, sim_milestone,
    sim_nest, sim_onboard, sim_password, sim_pawprints, sim_pedometer, sim_peek_box, sim_plant,
    sim_release, sim_reset_props, sim_say, sim_session, sim_skit, sim_text, sim_timer,
    sim_todo_clear, sim_treat, sim_weather, sim_windows, sim_yarn,
};
pub use terrain::dump_terrain;

/// 没给 --id 时找这个实例。
pub(crate) const DEFAULT_ID: &str = "cat-1";
/// 等实例回话的上限，对齐控制通道客户端超时（覆盖服务端全链路 10.5 秒）。
const TIMEOUT: Duration = whisker_platform::framing::CLIENT_TIMEOUT;
/// 找不到运行中的实例。
pub const EXIT_NOT_RUNNING: i32 = 4;

pub(crate) fn call(opts: &Opts, request: Value) -> io::Result<Value> {
    call_id(opts.get("id").unwrap_or(DEFAULT_ID), request)
}

/// 按实例 id 发一条控制请求，返回解析后的原始 JSON 回复（保留 `ok: false` 的结构化字段）。
fn call_raw_id(id: &str, request: Value) -> io::Result<Value> {
    let platform = crate::commands::default_platform();
    let id = id.to_string();
    let line = request.to_string();
    // 通道那头可能不回话，读取放到线程里，主线程掐时间。超时后那个线程留在读取里不管：
    // 进程随后就退出，不等的代价只是那条线程被直接结束。
    let (tx, rx) = mpsc::channel();
    let id_clone = id.clone();
    thread::spawn(move || {
        let _ = tx.send(platform.control_request(&id_clone, &line));
    });
    let reply = match rx.recv_timeout(TIMEOUT) {
        Ok(reply) => reply,
        Err(_) => {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("实例 {id} 在 {TIMEOUT:?} 内没有回应"),
            ));
        }
    };
    let reply = reply.map_err(|e| io::Error::new(e.kind(), format!("实例 {id} 没有回应：{e}")))?;
    serde_json::from_str(&reply).map_err(|e| io::Error::other(format!("实例回复不是 JSON：{e}")))
}

fn check_reply_ok(value: Value) -> io::Result<Value> {
    match value.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(value),
        _ => Err(io::Error::other(format!(
            "实例报错：{}",
            value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("未知错误")
        ))),
    }
}

/// 按实例 id 发一条控制请求，等一句 `ok: true` 回复。
pub(crate) fn call_id(id: &str, request: Value) -> io::Result<Value> {
    check_reply_ok(call_raw_id(id, request)?)
}

/// 通知运行中实例热重载的结果。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReloadStatus {
    Reloaded,
    NotRunning,
    /// 连上了实例但未及时收到回复：命令行等满超时，或管道线程替主循环返回了超时。
    /// 未被主循环认领的请求已经 CAS 作废，只有已认领的仍会执行完。
    NoAnswer(String),
    /// 实例未收到，或返回了错误（例如正在退出）。
    Failed(String),
}

/// 按控制通道返回结果归类热重载状态。
pub(crate) fn classify_reload(result: io::Result<Value>) -> ReloadStatus {
    match result {
        Ok(_) => ReloadStatus::Reloaded,
        Err(e) if e.kind() == io::ErrorKind::NotFound => ReloadStatus::NotRunning,
        Err(e)
            if e.kind() == io::ErrorKind::TimedOut
                || e.to_string().contains(crate::runtime::LOOP_NO_ANSWER) =>
        {
            ReloadStatus::NoAnswer(e.to_string())
        }
        Err(e) => ReloadStatus::Failed(e.to_string()),
    }
}

/// 通知指定实例执行一条无参重载命令（如 `mod-reload`、`reload-reminders`、`reload-settings`）。
pub(crate) fn notify_reload(id: &str, cmd: &str) -> ReloadStatus {
    classify_reload(call_id(id, json!({"cmd": cmd})))
}

pub(crate) fn finish(
    result: io::Result<Value>,
    json: bool,
    summary: impl Fn(&Value) -> String,
) -> io::Result<i32> {
    match result {
        Ok(value) => {
            if json {
                println!("{value}");
            } else {
                println!("{}", summary(&value));
            }
            Ok(0)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let hint = format!("实例没在跑：{e}");
            if json {
                println!("{}", json!({"ok": false, "error": hint}));
            } else {
                eprintln!("voocat: {hint}");
            }
            Ok(EXIT_NOT_RUNNING)
        }
        // 其余都是运行失败，记 1，不是用法错误的 2。
        Err(e) => Ok(crate::cli::runtime_failure(&e, json)),
    }
}

pub fn status(opts: &Opts, json: bool) -> io::Result<i32> {
    let result = call(opts, json!({"cmd": "status"}));
    finish(result, json, status_text)
}

/// 人读的一行状态。位置与尺寸取自实例报的 `rect`，单位物理像素。
fn status_text(v: &Value) -> String {
    let rect = &v["rect"];
    let memory = &v["memory"];
    let session = &v["session"];
    let kb = |bytes: &Value| bytes.as_u64().map(|b| b / 1024).unwrap_or(0);
    format!(
        "实例 {} pid {} 运行 {} 秒 {} 帧\n位置 {} {} 尺寸 {} {} 缩放 {} 穿透 {}\n内存 工作集 {} KB 私有 {} KB\n会话 {} 交互 {}\n日志 {}",
        v["id"],
        v["pid"],
        v["uptime_ms"].as_u64().map(|ms| ms / 1000).unwrap_or(0),
        v["frames"],
        rect["x"],
        rect["y"],
        rect["w"],
        rect["h"],
        v["scale"],
        v["click_through"],
        kb(&memory["working_set_bytes"]),
        kb(&memory["private_bytes"]),
        session["id"],
        session["interactive"],
        v["log"].as_str().unwrap_or("?"),
    )
}

pub fn frame(opts: &Opts, json: bool) -> io::Result<i32> {
    let mut request = json!({"cmd": "frame"});
    if let Some(out) = opts.get("out") {
        request["path"] = json!(out);
    }
    finish(call(opts, request), json, |v| {
        format!(
            "窗口截图已存 {} {}x{}",
            v["path"].as_str().unwrap_or("?"),
            v["width"],
            v["height"]
        )
    })
}

pub fn stop(opts: &Opts, json: bool) -> io::Result<i32> {
    let result = call(opts, json!({"cmd": "stop", "reason": "stop 命令"}));
    finish(result, json, |_| "已通知实例退出".to_string())
}

pub fn shot(opts: &Opts, json: bool) -> io::Result<i32> {
    let mut request = json!({"cmd": "shot"});
    if let Some(out) = opts.get("out") {
        request["path"] = json!(out);
    }
    let padding: Option<i64> = opts.number("padding").map_err(crate::cli::usage)?;
    if let Some(padding) = padding {
        request["padding"] = json!(padding);
    }
    finish(call(opts, request), json, |v| {
        format!(
            "截图已存 {} {}x{}",
            v["path"].as_str().unwrap_or("?"),
            v["width"],
            v["height"]
        )
    })
}

#[cfg(test)]
mod tests;
