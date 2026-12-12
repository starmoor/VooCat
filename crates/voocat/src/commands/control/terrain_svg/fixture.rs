//! 地形诊断 SVG 的 JSON fixture 解析与几何校验。

use std::io;

use serde_json::Value;
use whisker_core::{
    apps::Category,
    geom::{Rect, safe_scale},
    perceive::WindowInfo,
};

use super::DEFAULT_WORK;

fn parse_rect_obj(val: &Value, label: &str) -> io::Result<Rect> {
    let obj = val
        .as_object()
        .ok_or_else(|| crate::cli::usage(format!("{label} 必须是含 x/y/w/h 的对象")))?;
    let get_i32 = |k: &str| -> io::Result<i32> {
        obj.get(k)
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| crate::cli::usage(format!("{label}.{k} 必须是合法整数")))
    };
    let (x, y, w, h) = (get_i32("x")?, get_i32("y")?, get_i32("w")?, get_i32("h")?);
    if w <= 0 || h <= 0 {
        return Err(crate::cli::usage(format!("{label} 宽高必须为正整数")));
    }
    Ok(Rect::new(x, y, w, h))
}

fn parse_category(val: Option<&Value>) -> Category {
    match val.and_then(Value::as_str).unwrap_or("") {
        "工作" | "work" | "Work" => Category::Work,
        "聊天" | "chat" | "Chat" | "comms" | "Comms" => Category::Comms,
        "影音" | "media" | "Media" => Category::Media,
        "浏览" | "browser" | "Browser" => Category::Browser,
        _ => Category::Other,
    }
}

fn parse_window_entry(val: &Value, idx: usize) -> io::Result<WindowInfo> {
    let obj = val
        .as_object()
        .ok_or_else(|| crate::cli::usage(format!("windows[{idx}] 必须是 JSON 对象")))?;
    let id = obj
        .get("id")
        .and_then(Value::as_u64)
        .filter(|&n| n > 0)
        .ok_or_else(|| crate::cli::usage(format!("windows[{idx}].id 必须是正整数")))?;
    let pid = obj
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);
    let rect = match obj.get("rect") {
        Some(r) => parse_rect_obj(r, &format!("windows[{idx}].rect"))?,
        None => parse_rect_obj(val, &format!("windows[{idx}]"))?,
    };
    let minimized = obj
        .get("minimized")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fullscreen = !minimized
        && obj
            .get("fullscreen")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    Ok(WindowInfo {
        id,
        pid,
        rect,
        // 严格丢弃任何可能传入的标题/可执行名，SVG 诊断图仅含脱敏几何。
        title: String::new(),
        app: String::new(),
        category: parse_category(obj.get("category")),
        minimized,
        fullscreen,
    })
}

pub(super) fn parse_fixture(
    parsed: &Value,
) -> io::Result<(Rect, f32, Vec<WindowInfo>, Option<String>)> {
    if let Some(arr) = parsed.as_array() {
        let mut wins = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            wins.push(parse_window_entry(item, i)?);
        }
        return Ok((DEFAULT_WORK, 1.0, wins, None));
    }
    let obj = parsed.as_object().ok_or_else(|| {
        crate::cli::usage("fixture 必须是窗口数组或 dump-terrain 快照对象".into())
    })?;
    let scale = match obj.get("scale") {
        None => 1.0,
        Some(v) => {
            let s = v
                .as_f64()
                .ok_or_else(|| crate::cli::usage("fixture.scale 必须是数值".into()))?;
            if !s.is_finite() || s <= 0.0 || s > 8.0 {
                return Err(crate::cli::usage(format!(
                    "fixture.scale 超出有效范围：{s}"
                )));
            }
            safe_scale(s as f32)
        }
    };
    let work = match obj.get("work") {
        Some(v) => parse_rect_obj(v, "fixture.work")?,
        None => DEFAULT_WORK,
    };
    let arr = obj
        .get("windows")
        .and_then(Value::as_array)
        .ok_or_else(|| crate::cli::usage("fixture 缺少 windows 数组".into()))?;
    let mut wins = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        wins.push(parse_window_entry(item, i)?);
    }
    let source = obj
        .get("source")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    Ok((work, scale, wins, source))
}
