//! 脱敏桌面地形快照导出（`dump-terrain`）：白名单裁剪窗口字段并确保控制回复不超单行帧上限。

use serde_json::{Value, json};
use whisker_core::{geom::safe_scale, perceive::WindowInfo, terrain::MAX_WINDOWS};
use whisker_platform::framing::MAX_LINE;

use super::{App, error, rect_json};

/// 导出 fixture 的格式版本，供后续离线回放与兼容性校验使用。
const SCHEMA_VERSION: u32 = 1;

struct DumpMeta {
    source: &'static str,
    scale: f32,
    dpi: u32,
    monitor: usize,
    work: Value,
    monitors: Vec<Value>,
}

/// 严格白名单序列化单个窗口，剔除 `title` 与 `app`（及任何潜在路径/标题隐私）。
fn sanitize_window(w: &WindowInfo) -> Value {
    json!({
        "id": w.id,
        "pid": w.pid,
        "rect": rect_json(w.rect),
        "minimized": w.minimized,
        "fullscreen": w.fullscreen,
        "category": w.category.label(),
    })
}

/// 组装 `dump-terrain` 控制回复；若超出 `max_line`（预留 1 字节 `\n`），从尾部裁剪窗口并标记 `truncated: true`。
fn fit_reply(
    meta: &DumpMeta,
    mut windows: Vec<Value>,
    total_windows: usize,
    mut truncated: bool,
    max_line: usize,
) -> Value {
    let build = |wins: &[Value], trunc: bool| {
        json!({
            "ok": true,
            "schema_version": SCHEMA_VERSION,
            "source": meta.source,
            "scale": meta.scale,
            "dpi": meta.dpi,
            "monitor": meta.monitor,
            "work": &meta.work,
            "monitors": &meta.monitors,
            "windows": wins,
            "total_windows": total_windows,
            "truncated": trunc,
        })
    };
    loop {
        let reply = build(&windows, truncated);
        // `framing::write_line` 校验 `bytes.len() + 1 > max_len`，此处严格预留行尾 `\n`。
        if reply.to_string().len() < max_line {
            return reply;
        }
        if windows.pop().is_none() {
            return error(&format!(
                "地形快照元信息超过控制通道 {max_line} 字节单行上限"
            ));
        }
        truncated = true;
    }
}

/// 抓取运行中实例的当前桌面地形快照（仅经控制面，不触碰离线平台枚举）。
pub(super) fn dump_terrain(app: &App) -> Value {
    let source = if app.windows_override.is_some() {
        "override"
    } else {
        "live"
    };
    let raw = match app.snapshot() {
        Ok(list) => list,
        Err(e) => return error(&format!("枚举可见窗口失败：{e}")),
    };
    let total_windows = raw.len();
    let truncated = total_windows > MAX_WINDOWS;
    let windows: Vec<Value> = raw.iter().take(MAX_WINDOWS).map(sanitize_window).collect();
    let scale = safe_scale(app.scale);
    let dpi = (scale * 96.0).round() as u32;
    let meta = DumpMeta {
        source,
        scale,
        dpi,
        monitor: app.monitor,
        work: rect_json(app.world.work()),
        monitors: app
            .monitors
            .iter()
            .map(|m| json!({"bounds": rect_json(m.bounds), "work": rect_json(m.work), "primary": m.primary}))
            .collect(),
    };
    fit_reply(&meta, windows, total_windows, truncated, MAX_LINE)
}

#[cfg(test)]
mod tests;
