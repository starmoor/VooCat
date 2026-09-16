//! status、stop、shot、frame 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。

use std::{io, sync::mpsc, thread, time::Duration};

use serde_json::{Value, json};

use crate::cli::Opts;

/// 没给 --id 时找这个实例。
const DEFAULT_ID: &str = "cat-1";
/// 等实例回话的上限。
const TIMEOUT: Duration = Duration::from_secs(5);
/// 找不到运行中的实例。
pub const EXIT_NOT_RUNNING: i32 = 4;

fn call(opts: &Opts, request: Value) -> io::Result<Value> {
    let platform = crate::commands::default_platform();
    let id = opts.get("id").unwrap_or(DEFAULT_ID).to_string();
    let line = request.to_string();
    // 通道那头可能不回话，读取放到线程里，主线程掐时间。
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
    let value: Value = serde_json::from_str(&reply)
        .map_err(|e| io::Error::other(format!("实例回复不是 JSON：{e}")))?;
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

fn finish(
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
        Err(e) => {
            if json {
                println!("{}", json!({"ok": false, "error": e.to_string()}));
                Ok(1)
            } else {
                Err(e)
            }
        }
    }
}

pub fn status(opts: &Opts, json: bool) -> io::Result<i32> {
    let result = call(opts, json!({"cmd": "status"}));
    finish(result, json, |v| {
        let pos = &v["pos"];
        let size = &v["size"];
        let memory = &v["memory"];
        let session = &v["session"];
        format!(
            "实例 {} pid {} 运行 {} 秒 {} 帧\n位置 {} {} 尺寸 {} {} 缩放 {} 穿透 {}\n内存 工作集 {} KB 私有 {} KB\n会话 {} 交互 {}\n日志 {}",
            v["id"],
            v["pid"],
            v["uptime_ms"].as_u64().map(|ms| ms / 1000).unwrap_or(0),
            v["frames"],
            pos["x"],
            pos["y"],
            size["x"],
            size["y"],
            v["scale"],
            v["click_through"],
            memory["working_set_bytes"]
                .as_u64()
                .map(|b| b / 1024)
                .unwrap_or(0),
            memory["private_bytes"]
                .as_u64()
                .map(|b| b / 1024)
                .unwrap_or(0),
            session["id"],
            session["interactive"],
            v["log"].as_str().unwrap_or("?"),
        )
    })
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

/// 测试用：把实例看到的光标位置替换成给定值。
pub fn sim_cursor(opts: &Opts, json: bool) -> io::Result<i32> {
    let x: i64 = opts
        .number("x")
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-cursor 需要 --x"))?;
    let y: i64 = opts
        .number("y")
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-cursor 需要 --y"))?;
    let secs: Option<u64> = opts.number("secs").map_err(io::Error::other)?;
    let mut request = json!({"cmd": "sim-cursor", "x": x, "y": y});
    if let Some(secs) = secs {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入光标位置".to_string())
}

/// 测试用：模拟一次从当前光标处开始的左键拖动。
pub fn sim_drag(opts: &Opts, json: bool) -> io::Result<i32> {
    let dx: i64 = opts
        .number("dx")
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-drag 需要 --dx"))?;
    let dy: i64 = opts
        .number("dy")
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-drag 需要 --dy"))?;
    finish(
        call(opts, json!({"cmd": "sim-drag", "dx": dx, "dy": dy})),
        json,
        |v| format!("拖动完成，窗口现在在 {} {}", v["x"], v["y"]),
    )
}

/// 测试用：撤销光标注入。
pub fn sim_release(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-release"})), json, |_| {
        "已撤销光标注入".to_string()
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
    let padding: Option<i64> = opts.number("padding").map_err(io::Error::other)?;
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
