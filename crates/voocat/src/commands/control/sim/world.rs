//! 窗口地形注入、跳跃与开箱交互（`sim-windows`/`sim-jump`/`sim-onboard`/`sim-text`/`sim-call`）控制命令实现。

use std::{
    fs::File,
    io::{self, Read},
};

use serde_json::{Value, json};

use crate::cli::Opts;

use super::super::{DEFAULT_ID, call, call_raw_id, check_reply_ok, finish, terrain};

/// 按控制通道单行帧上限（64 KiB）有界读取 UTF-8 文本，超出直接拒收。
pub(in super::super) fn read_bounded(
    reader: impl Read,
    limit: usize,
    label: &str,
) -> io::Result<String> {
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

pub(in super::super) fn load_sim_windows_json(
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
