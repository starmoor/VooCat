//! 控制协议 `sim-windows` 窗口列表解析与边界校验。

use std::collections::HashSet;

use serde_json::Value;
use whisker_core::{apps, geom::Rect, perceive::WindowInfo};

use super::{Control, coordinate};

/// `sim-windows` 单次允许注入的最大窗口数（高于 `MAX_WINDOWS = 64` 以覆盖截断测试，同时防止 OOM）。
const MAX_SIM_WINDOWS: usize = 256;
/// `sim-windows` 单条窗口的 `title`/`app` 最大字符数，防止直接调用 `parse()` 时构造超大字符串。
const MAX_SIM_WINDOW_TEXT_CHARS: usize = 256;

fn opt_bool(value: &Value, field: &str, ctx: &str) -> Result<bool, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("{ctx} 的 {field} 必须是布尔值")),
    }
}

fn opt_text(value: &Value, field: &str, ctx: &str) -> Result<Option<String>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| format!("{ctx} 的 {field} 必须是字符串"))?;
            if s.chars().count() > MAX_SIM_WINDOW_TEXT_CHARS {
                return Err(format!(
                    "{ctx} 的 {field} 超过 {MAX_SIM_WINDOW_TEXT_CHARS} 个字符"
                ));
            }
            Ok(Some(s.to_string()))
        }
    }
}

pub(super) fn parse_sim_windows(value: &Value) -> Result<Control, String> {
    let clear = opt_bool(value, "clear", "sim-windows")?;
    if clear {
        if value.get("windows").is_some_and(|v| !v.is_null()) {
            return Err("sim-windows 不能同时传 clear 与 windows".into());
        }
        return Ok(Control::SimWindows { windows: None });
    }
    let arr = value
        .get("windows")
        .and_then(Value::as_array)
        .ok_or("sim-windows 需要 windows 数组或 clear: true")?;
    if arr.len() > MAX_SIM_WINDOWS {
        return Err(format!("sim-windows 窗口数量超上限：{MAX_SIM_WINDOWS}"));
    }
    let mut seen_ids = HashSet::with_capacity(arr.len());
    let mut windows = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let ctx = format!("sim-windows[{i}]");
        if !item.is_object() {
            return Err(format!("{ctx} 必须是对象"));
        }
        let id = item
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("{ctx} 需要无符号整数 id"))?;
        if id == 0 {
            return Err(format!("{ctx} 的 id 不能为 0"));
        }
        if !seen_ids.insert(id) {
            return Err(format!("{ctx} 的 id 重复：{id}"));
        }
        let rect_val = match item.get("rect") {
            None => item,
            Some(v) if v.is_object() => v,
            Some(_) => return Err(format!("{ctx} 的 rect 必须是对象")),
        };
        let rect = Rect::new(
            coordinate(rect_val, &ctx, "x")?,
            coordinate(rect_val, &ctx, "y")?,
            coordinate(rect_val, &ctx, "w")?,
            coordinate(rect_val, &ctx, "h")?,
        );
        if rect.w <= 0 || rect.h <= 0 {
            return Err(format!("{ctx} 的 w 与 h 必须大于 0"));
        }
        let pid = match item.get("pid") {
            None | Some(Value::Null) => 1,
            Some(v) => {
                let n = v
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| format!("{ctx} 的 pid 非法"))?;
                if n == 0 {
                    return Err(format!("{ctx} 的 pid 不能为 0"));
                }
                n
            }
        };
        let title = opt_text(item, "title", &ctx)?.unwrap_or_else(|| format!("sim-{id}"));
        let app = opt_text(item, "app", &ctx)?.unwrap_or_else(|| "sim.exe".into());
        let category = match opt_text(item, "category", &ctx)? {
            Some(raw) => apps::Category::from_label(&raw)
                .ok_or_else(|| format!("{ctx} 的 category 不认识：{raw}"))?,
            None => apps::classify(&app, &title).category,
        };
        let minimized = opt_bool(item, "minimized", &ctx)?;
        let fullscreen = !minimized && opt_bool(item, "fullscreen", &ctx)?;
        windows.push(WindowInfo {
            id,
            pid,
            rect,
            title,
            app,
            category,
            minimized,
            fullscreen,
        });
    }
    Ok(Control::SimWindows {
        windows: Some(windows),
    })
}
