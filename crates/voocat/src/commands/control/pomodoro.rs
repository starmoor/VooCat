//! `voocat pomodoro` 命令行子命令实现：校验预设/自定义互斥参数并通过控制通道驱动实例番茄钟。

use std::io;

use serde_json::{Value, json};
use whisker_core::pomodoro::{MAX_MINUTES, MIN_MINUTES};

use crate::cli::Opts;

use super::{call, finish};

fn parse_minutes(opts: &Opts, name: &str) -> io::Result<Option<u16>> {
    let Some(val) = opts.number::<u16>(name).map_err(crate::cli::usage)? else {
        return Ok(None);
    };
    if !(MIN_MINUTES..=MAX_MINUTES).contains(&val) {
        return Err(crate::cli::usage(format!(
            "--{name} 必须在 {MIN_MINUTES}..={MAX_MINUTES} 分钟之间：{val}"
        )));
    }
    Ok(Some(val))
}

fn format_summary(v: &Value) -> String {
    let p = &v["pomodoro"];
    let phase = match p["phase"].as_str() {
        Some("focus") => "专注中",
        Some("break") => "休息中",
        _ => "未启动",
    };
    let paused = if p["paused"].as_bool().unwrap_or(false) {
        "（已暂停）"
    } else {
        ""
    };
    let remaining = p["remaining_label"].as_str().unwrap_or("00:00");
    let cycle = p["cycle"].as_u64().unwrap_or(0);
    let completed = p["completed_cycles"].as_u64().unwrap_or(0);
    format!("番茄钟：{phase}{paused} 剩余 {remaining}（第 {cycle} 轮，已完成 {completed} 轮）")
}

/// 启动番茄钟：默认 `25/5`；支持 `--preset 25/5|50/10` 或 `--focus <分钟> --break <分钟>`（互斥）。
pub fn pomodoro_start(opts: &Opts, json: bool) -> io::Result<i32> {
    let preset = opts.get("preset");
    let focus = parse_minutes(opts, "focus")?;
    let brk = parse_minutes(opts, "break")?;
    if preset.is_some() && (focus.is_some() || brk.is_some()) {
        return Err(crate::cli::usage(
            "--preset 不能与 --focus/--break 同时使用".into(),
        ));
    }
    let mut request = json!({"cmd": "pomodoro", "action": "start"});
    match (preset, focus, brk) {
        (Some(p @ ("25/5" | "50/10")), None, None) => {
            request["preset"] = json!(p);
        }
        (Some(other), None, None) => {
            return Err(crate::cli::usage(format!(
                "--preset 仅支持 25/5 或 50/10：{other}"
            )));
        }
        (None, Some(f), Some(b)) => {
            request["focus_mins"] = json!(f);
            request["break_mins"] = json!(b);
        }
        (None, Some(_), None) | (None, None, Some(_)) => {
            return Err(crate::cli::usage("--focus 与 --break 必须同时提供".into()));
        }
        (None, None, None) => {}
        (Some(_), _, _) => unreachable!("checked above"),
    }
    finish(call(opts, request), json, format_summary)
}

pub fn pomodoro_pause(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(
        call(opts, json!({"cmd": "pomodoro", "action": "pause"})),
        json,
        format_summary,
    )
}

pub fn pomodoro_resume(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(
        call(opts, json!({"cmd": "pomodoro", "action": "resume"})),
        json,
        format_summary,
    )
}

pub fn pomodoro_skip(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(
        call(opts, json!({"cmd": "pomodoro", "action": "skip"})),
        json,
        format_summary,
    )
}

pub fn pomodoro_stop(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(
        call(opts, json!({"cmd": "pomodoro", "action": "stop"})),
        json,
        format_summary,
    )
}

pub fn pomodoro_status(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(
        call(opts, json!({"cmd": "pomodoro", "action": "status"})),
        json,
        format_summary,
    )
}
