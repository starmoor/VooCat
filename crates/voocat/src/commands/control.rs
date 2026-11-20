//! status、stop、shot、frame、pomodoro 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。
//! 子模块导航：地形快照 `terrain`、地形诊断图 `terrain_svg`、番茄钟 `pomodoro`。

use std::{
    fs::File,
    io::{self, Read},
    sync::mpsc,
    thread,
    time::Duration,
};

use serde_json::{Value, json};

use crate::cli::Opts;

mod pomodoro;
mod terrain;
mod terrain_svg;
pub use pomodoro::{
    pomodoro_pause, pomodoro_resume, pomodoro_skip, pomodoro_start, pomodoro_status, pomodoro_stop,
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

/// 测试用：把实例看到的光标位置替换成给定值。
pub fn sim_cursor(opts: &Opts, json: bool) -> io::Result<i32> {
    let x: i64 = opts
        .number("x")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-cursor 需要 --x"))?;
    let y: i64 = opts
        .number("y")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-cursor 需要 --y"))?;
    let secs: Option<u64> = opts.number("secs").map_err(crate::cli::usage)?;
    let mut request = json!({"cmd": "sim-cursor", "x": x, "y": y});
    if let Some(secs) = secs {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入光标位置".to_string())
}

/// 测试用：模拟一次从当前光标处开始的左键拖动；传 `--hold-ms` 可保持悬空指定毫秒后再松手。
pub fn sim_drag(opts: &Opts, json: bool) -> io::Result<i32> {
    let dx: i64 = opts
        .number("dx")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-drag 需要 --dx"))?;
    let dy: i64 = opts
        .number("dy")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-drag 需要 --dy"))?;
    let hold_ms: Option<u64> = opts.number("hold-ms").map_err(crate::cli::usage)?;
    let mut req = json!({"cmd": "sim-drag", "dx": dx, "dy": dy});
    if let Some(ms) = hold_ms {
        if ms > 30_000 {
            return Err(crate::cli::usage("--hold-ms 不能超过 30000 毫秒".into()));
        }
        req["hold_ms"] = json!(ms);
    }
    finish(call(opts, req), json, |v| {
        if let Some(ms) = v["holding_ms"].as_u64() {
            format!(
                "拖动悬空中（{} ms 后松手），窗口在 {} {}",
                ms, v["x"], v["y"]
            )
        } else {
            format!("拖动完成，窗口现在在 {} {}", v["x"], v["y"])
        }
    })
}

/// 测试用：绕过冷却与概率强制触发单个微动作。
pub fn sim_micro(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(raw) = id else {
        return Err(crate::cli::usage(
            "用法：voocat sim-micro <ear_twitch|scruff_struggle|held_curl|sneeze|stumble|tail_glance|dream_kick|keyboard_mash|groom_pause|ledge_dangle|head_tilt> [--variant N] [--id 实例]"
                .into(),
        ));
    };
    let Some(parsed) = whisker_core::behavior::MicroId::parse(raw) else {
        return Err(crate::cli::usage(format!("未知微动作 {raw}")));
    };
    let mut req = json!({"cmd": "sim-micro", "id": parsed.as_str()});
    if let Some(variant) = opts.number::<u8>("variant").map_err(crate::cli::usage)? {
        req["variant"] = json!(variant);
    }
    finish(call(opts, req), json, |v| {
        format!("已触发微动作 {}", v["micro"].as_str().unwrap_or("?"))
    })
}

/// 测试用：注入一次前台窗口切换。
pub fn sim_focus(opts: &Opts, json: bool) -> io::Result<i32> {
    let exe = opts
        .get("exe")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-focus 需要 --exe"))?;
    let mut request = json!({"cmd": "sim-focus", "exe": exe});
    if let Some(title) = opts.get("title") {
        request["title"] = json!(title);
    }
    // 时长写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
    if let Some(secs) = opts.number::<u64>("secs").map_err(crate::cli::usage)? {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入前台窗口".to_string())
}

/// 测试用：注入空闲时长。
pub fn sim_idle(opts: &Opts, json: bool) -> io::Result<i32> {
    // 值写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
    let ms: u64 = opts
        .number("ms")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-idle 需要 --ms"))?;
    let mut request = json!({"cmd": "sim-idle", "ms": ms});
    let secs: Option<u64> = opts.number("secs").map_err(crate::cli::usage)?;
    if let Some(secs) = secs {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入空闲时长".to_string())
}

/// 测试用：把本地时间挪到别的时间段。
/// 数值写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
pub fn sim_clock(opts: &Opts, json: bool) -> io::Result<i32> {
    let offset: i64 = opts
        .number("offset-secs")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "sim-clock 需要 --offset-secs")
        })?;
    let mut request = json!({"cmd": "sim-clock", "offset_secs": offset});
    if let Some(secs) = opts.number::<u64>("secs").map_err(crate::cli::usage)? {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已挪动本地时间".to_string())
}

/// 测试用：注入锁屏等会话事件。
pub fn sim_session(opts: &Opts, json: bool) -> io::Result<i32> {
    let what = opts
        .get("what")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-session 需要 --what"))?;
    let mut request = json!({"cmd": "sim-session", "what": what});
    if let Some(ago) = opts.number::<u64>("ago-ms").map_err(crate::cli::usage)? {
        request["ago_ms"] = json!(ago);
    }
    finish(call(opts, request), json, |_| "已注入会话事件".to_string())
}

/// 测试用：让猫说一句话（支持 `--kind passive|interactive|ack`）。
pub fn sim_say(opts: &Opts, json: bool) -> io::Result<i32> {
    say(None, opts, json)
}

/// 控制面 `voocat say <text> [--kind passive|interactive|ack]`（亦支持 `--text`）。
pub fn say(positional_text: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let text = positional_text
        .or_else(|| opts.get("text"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-say 需要 --text"))?;
    let mut request = json!({"cmd": "sim-say", "text": text});
    // 毫秒数写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
    if let Some(ms) = opts.number::<u64>("ms").map_err(crate::cli::usage)? {
        request["ms"] = json!(ms);
    }
    if let Some(raw_kind) = opts.get("kind") {
        let Some(parsed) = whisker_core::behavior::SpeechKind::parse(raw_kind) else {
            return Err(crate::cli::usage(format!(
                "--kind 只能是 passive、interactive 或 ack：{raw_kind}"
            )));
        };
        let label = match parsed {
            whisker_core::behavior::SpeechKind::Passive => "passive",
            whisker_core::behavior::SpeechKind::Interactive => "interactive",
            whisker_core::behavior::SpeechKind::AckRequired => "ack",
        };
        request["kind"] = json!(label);
    }
    finish(call(opts, request), json, |_| "已让它说话".to_string())
}

/// 测试用：对猫做一件事。
pub fn sim_action(opts: &Opts, json: bool) -> io::Result<i32> {
    let what = opts
        .get("what")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-action 需要 --what"))?;
    finish(
        call(opts, json!({"cmd": "sim-action", "what": what})),
        json,
        |_| "已做这个动作".to_string(),
    )
}

/// 测试用：撤销光标注入。
pub fn sim_release(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-release"})), json, |_| {
        "已撤销光标注入".to_string()
    })
}

/// 测试用：注入密码框焦点信号。
pub fn sim_password(state: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let on = match state {
        Some("on") => true,
        Some("off") => false,
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-password on|off [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-password", "on": on})),
        json,
        |_| {
            if on {
                "已注入密码框聚焦".to_string()
            } else {
                "已取消密码框聚焦".to_string()
            }
        },
    )
}

/// 按控制通道单行帧上限（64 KiB）有界读取 UTF-8 文本，超出直接拒收。
fn read_bounded(reader: impl Read, limit: usize, label: &str) -> io::Result<String> {
    let mut buf = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| io::Error::new(e.kind(), format!("读取 {label} 失败：{e}")))?;
    if buf.len() > limit {
        return Err(crate::cli::usage(format!("{label} 超过 {limit} 字节上限")));
    }
    String::from_utf8(buf).map_err(|e| crate::cli::usage(format!("{label} 不是合法 UTF-8：{e}")))
}

fn load_sim_windows_json(
    file: Option<&str>,
    raw: Option<&str>,
) -> io::Result<(&'static str, String)> {
    if let Some(path) = file {
        let limit = whisker_platform::framing::MAX_LINE;
        let text = if path == "-" {
            read_bounded(io::stdin().lock(), limit, "--file stdin")?
        } else {
            let f = File::open(path)
                .map_err(|e| io::Error::new(e.kind(), format!("打不开 --file {path}：{e}")))?;
            read_bounded(f, limit, "--file")?
        };
        Ok(("--file", text))
    } else {
        Ok(("--windows", raw.unwrap_or_default().to_string()))
    }
}

/// 测试用：注入可见窗口列表（Z 序从前到后）或清除注入。
pub fn sim_windows(opts: &Opts, json: bool) -> io::Result<i32> {
    let clear = opts.has("clear");
    let raw = opts.get("windows");
    let file = opts.get("file");
    let chosen = usize::from(clear) + usize::from(raw.is_some()) + usize::from(file.is_some());
    if chosen != 1 {
        return Err(crate::cli::usage(
            "用法：voocat sim-windows (--windows JSON数组 | --file <路径|-> | --clear) [--id 实例]"
                .into(),
        ));
    }
    let request = if clear {
        json!({"cmd": "sim-windows", "clear": true})
    } else {
        let (label, text) = load_sim_windows_json(file, raw)?;
        let parsed: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| crate::cli::usage(format!("{label} 不是合法 JSON：{e}")))?;
        let windows = terrain::extract_sim_windows(parsed, file.is_some(), label)?;
        let req = json!({"cmd": "sim-windows", "windows": windows});
        let limit = whisker_platform::framing::MAX_LINE;
        if req.to_string().len() + 1 > limit {
            return Err(crate::cli::usage(format!(
                "{label} 封装后超过控制通道 {limit} 字节上限"
            )));
        }
        req
    };
    finish(call(opts, request), json, |v| {
        if v["cleared"].as_bool().unwrap_or(false) {
            if v["refreshed"].as_bool().unwrap_or(true) {
                "已清除窗口注入".to_string()
            } else {
                "已清除窗口注入（刷新真实窗口快照失败，将稍后重试）".to_string()
            }
        } else {
            format!("已注入 {} 个可见窗口", v["count"].as_u64().unwrap_or(0))
        }
    })
}

/// 测试用：无视 1200ms 稳定门控发起单跳或多跳连续跳跃（`--target 0` 跳回地面）。
pub fn sim_jump(opts: &Opts, json: bool) -> io::Result<i32> {
    let target: Option<u64> = opts.number("target").map_err(crate::cli::usage)?;
    let mut request = json!({"cmd": "sim-jump"});
    if let Some(id) = target {
        request["target"] = json!(id);
    }
    let id = opts.get("id").unwrap_or(DEFAULT_ID);
    let result = match call_raw_id(id, request) {
        Ok(v) if json && v.get("ok").and_then(Value::as_bool) != Some(true) => {
            println!("{v}");
            return Ok(1);
        }
        Ok(v) => check_reply_ok(v),
        Err(e) => Err(e),
    };
    finish(result, json, |v| {
        let hops = v["hops"].as_u64().unwrap_or(1);
        if hops > 1 {
            format!(
                "已发起连跳（{hops} 跳），目标 {}，最终落点 ({}, {})",
                v["target_label"].as_str().unwrap_or("?"),
                v["land_x"],
                v["land_y"]
            )
        } else {
            format!(
                "已发起 {} 跳跃，目标 {}，落点 ({}, {})",
                v["kind"].as_str().unwrap_or("?"),
                v["target_label"].as_str().unwrap_or("?"),
                v["land_x"],
                v["land_y"]
            )
        }
    })
}

/// 测试用：启动或跳转到指定开箱幕次。
pub fn sim_onboard(opts: &Opts, json: bool) -> io::Result<i32> {
    let mut request = json!({"cmd": "sim-onboard"});
    if let Some(act) = opts.get("act") {
        request["act"] = json!(act);
    }
    if opts.has("replay") {
        request["replay"] = json!(true);
    }
    finish(call(opts, request), json, |v| {
        format!("开箱幕次：{}", v["onboard"].as_str().unwrap_or("无"))
    })
}

/// 测试用：向第三幕鱼形铭牌注入聚焦、文字、确认或跳过。
pub fn sim_text(opts: &Opts, json: bool) -> io::Result<i32> {
    let mut request = json!({
        "cmd": "sim-text",
        "confirm": opts.has("confirm"),
        "skip": opts.has("skip"),
        "focus": opts.has("focus"),
    });
    if let Some(text) = opts.get("text") {
        request["text"] = json!(text);
    } else if !opts.has("skip") && !opts.has("focus") {
        return Err(crate::cli::usage(
            "sim-text 需要 --text、--focus 或 --skip".into(),
        ));
    }
    finish(call(opts, request), json, |v| {
        format!(
            "已注入铭牌输入，当前幕次：{}",
            v["onboard"].as_str().unwrap_or("无")
        )
    })
}

/// 测试用：向第四幕呼叫喵星注入提交、先留着或跳过。
pub fn sim_call(opts: &Opts, json: bool) -> io::Result<i32> {
    let mut request = json!({
        "cmd": "sim-call",
        "keep": opts.has("keep"),
        "skip": opts.has("skip"),
    });
    if let Some(planet) = opts.get("planet") {
        request["planet"] = json!(planet);
    }
    if let Some(key) = opts.get("key") {
        request["key"] = json!(key);
    }
    if let Some(base_url) = opts.get("base-url") {
        request["base_url"] = json!(base_url);
    }
    if let Some(model) = opts.get("model") {
        request["model"] = json!(model);
    }
    finish(call(opts, request), json, |v| {
        format!(
            "已注入呼叫喵星，当前幕次：{}",
            v["onboard"].as_str().unwrap_or("无")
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
