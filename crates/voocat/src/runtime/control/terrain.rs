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
mod tests {
    use std::collections::BTreeSet;

    use whisker_core::{
        apps::Category,
        geom::{Point, Rect},
    };
    use whisker_platform::framing::write_line;

    use super::*;
    use crate::runtime::{
        control::{Control, parse},
        tests::{app, monitors},
    };

    fn sample_window(id: u64, category: Category) -> WindowInfo {
        WindowInfo {
            id,
            pid: 100 + id as u32,
            rect: Rect::new(10 * id as i32, 200, 320, 240),
            title: format!("机密文档-{id}-alice"),
            app: format!(r"C:\Users\alice\AppData\secret-{id}.exe"),
            category,
            minimized: false,
            fullscreen: false,
        }
    }

    #[test]
    fn dump_terrain_whitelists_fields_and_strips_privacy() {
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        app.scale = 1.5;
        let mut w1 = sample_window(11, Category::Work);
        w1.minimized = true;
        let mut w2 = sample_window(22, Category::Media);
        w2.fullscreen = true;
        app.windows_override = Some(vec![w1, w2]);

        let reply = dump_terrain(&app);
        let serialized = reply.to_string();
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["schema_version"], 1);
        assert_eq!(reply["source"], "override");
        assert_eq!(reply["scale"], 1.5);
        assert_eq!(reply["dpi"], 144);
        assert_eq!(reply["monitor"], 0);
        assert_eq!(reply["work"], json!({"x": 0, "y": 0, "w": 1920, "h": 1040}));
        assert_eq!(reply["total_windows"], 2);
        assert_eq!(reply["truncated"], false);

        for secret in [
            "机密文档",
            "alice",
            "AppData",
            "secret-",
            "title",
            "\"app\"",
        ] {
            assert!(
                !serialized.contains(secret),
                "泄露了 {secret}: {serialized}"
            );
        }

        let want_win_keys: BTreeSet<&str> =
            ["id", "pid", "rect", "minimized", "fullscreen", "category"]
                .into_iter()
                .collect();
        for win in reply["windows"].as_array().unwrap() {
            let keys: BTreeSet<&str> = win
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, want_win_keys, "{win}");
        }
        assert_eq!(reply["windows"][0]["category"], "工作");
        assert_eq!(reply["windows"][0]["minimized"], true);
        assert_eq!(reply["windows"][1]["category"], "看视频听歌");
        assert_eq!(reply["windows"][1]["fullscreen"], true);

        let want_mon_keys: BTreeSet<&str> = ["bounds", "work", "primary"].into_iter().collect();
        for mon in reply["monitors"].as_array().unwrap() {
            let keys: BTreeSet<&str> = mon
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, want_mon_keys, "{mon}");
        }

        let mut wire = Vec::new();
        write_line(&mut wire, &serialized, MAX_LINE).unwrap();
    }

    #[test]
    fn dump_terrain_caps_at_max_windows_and_preserves_z_order() {
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        app.windows_override = Some(
            (1..=70)
                .map(|i| sample_window(i, Category::Other))
                .collect(),
        );
        let reply = dump_terrain(&app);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["total_windows"], 70);
        assert_eq!(reply["truncated"], true);
        let wins = reply["windows"].as_array().unwrap();
        assert_eq!(wins.len(), MAX_WINDOWS);
        assert_eq!(wins[0]["id"], 1);
        assert_eq!(wins[MAX_WINDOWS - 1]["id"], MAX_WINDOWS as u64);
        assert!(reply.to_string().len() < MAX_LINE);
    }

    #[test]
    fn fit_reply_reserves_newline_and_errors_when_meta_exceeds_limit() {
        let meta = DumpMeta {
            source: "override",
            scale: 1.0,
            dpi: 96,
            monitor: 0,
            work: json!({"x": 0, "y": 0, "w": 1920, "h": 1040}),
            monitors: vec![json!({
                "bounds": {"x": 0, "y": 0, "w": 1920, "h": 1080},
                "work": {"x": 0, "y": 0, "w": 1920, "h": 1040},
                "primary": true
            })],
        };
        let wins = vec![
            sanitize_window(&sample_window(1, Category::Work)),
            sanitize_window(&sample_window(2, Category::Browser)),
        ];
        let full = fit_reply(&meta, wins.clone(), 2, false, MAX_LINE);
        let full_len = full.to_string().len();

        // 上限恰好等于正文长度时缺少 1 字节给 `\n`，必须裁掉尾部 1 个窗口并标记 truncated。
        let trimmed = fit_reply(&meta, wins, 2, false, full_len);
        assert_eq!(trimmed["ok"], true, "{trimmed}");
        assert_eq!(trimmed["truncated"], true);
        assert_eq!(trimmed["total_windows"], 2);
        assert_eq!(trimmed["windows"].as_array().unwrap().len(), 1);
        let mut wire = Vec::new();
        write_line(&mut wire, &trimmed.to_string(), full_len).unwrap();

        // 连 0 个窗口也放不下时返回明确错误而非超出帧边界。
        let too_small = fit_reply(&meta, Vec::new(), 0, false, 64);
        assert_eq!(too_small["ok"], false, "{too_small}");
        assert!(
            too_small["error"].as_str().unwrap().contains("单行上限"),
            "{too_small}"
        );
    }

    #[test]
    fn dump_terrain_round_trips_all_categories_through_sim_windows() {
        let cats = [
            Category::Work,
            Category::Browser,
            Category::Comms,
            Category::Media,
            Category::Game,
            Category::Reading,
            Category::System,
            Category::Other,
        ];
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        let input: Vec<WindowInfo> = cats
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let mut w = sample_window((i + 1) as u64, c);
                if i == 0 {
                    w.minimized = true;
                }
                if i == 1 {
                    w.fullscreen = true;
                }
                w
            })
            .collect();
        app.windows_override = Some(input.clone());

        let reply = dump_terrain(&app);
        let req = json!({"cmd": "sim-windows", "windows": reply["windows"]}).to_string();
        let Control::SimWindows {
            windows: Some(parsed),
        } = parse(&req).unwrap()
        else {
            panic!("预期解析为 SimWindows");
        };
        assert_eq!(parsed.len(), input.len());
        for (got, want) in parsed.iter().zip(&input) {
            assert_eq!(got.id, want.id);
            assert_eq!(got.pid, want.pid);
            assert_eq!(got.rect, want.rect);
            assert_eq!(got.minimized, want.minimized);
            assert_eq!(got.fullscreen, want.fullscreen);
            assert_eq!(got.category, want.category);
        }
    }
}
