//! `dump-terrain` 客户端命令与 `sim-windows --file` fixture 提取辅助函数。

use std::{io, path::Path};

use serde_json::{Value, json};
use whisker_core::paths::display_path;

use crate::cli::Opts;

use super::{EXIT_NOT_RUNNING, call};

/// 从 `sim-windows` 的已解析 JSON 中提取窗口数组；`allow_fixture` 为真时兼容 `dump-terrain` 快照对象。
pub(super) fn extract_sim_windows(
    parsed: Value,
    allow_fixture: bool,
    label: &str,
) -> io::Result<Value> {
    if parsed.is_array() {
        return Ok(parsed);
    }
    if allow_fixture && let Value::Object(mut map) = parsed {
        return match map.remove("windows") {
            Some(wins) if wins.is_array() => Ok(wins),
            Some(_) => Err(crate::cli::usage(format!(
                "{label} 的 windows 必须是窗口对象数组"
            ))),
            None => Err(crate::cli::usage(format!(
                "{label} 必须是窗口对象数组或包含 windows 数组的快照对象"
            ))),
        };
    }
    Err(crate::cli::usage(format!("{label} 必须是窗口对象数组")))
}

/// 校验并解析 `--out` 选项：`None` 或 `"-"` 表示写 stdout，空/纯空白路径报用法错误。
pub(super) fn parse_out_path(raw: Option<&str>) -> io::Result<Option<&str>> {
    match raw {
        None | Some("-") => Ok(None),
        Some(path) if path.trim().is_empty() => Err(crate::cli::usage("--out 路径不能为空".into())),
        Some(path) => Ok(Some(path)),
    }
}

/// 去掉控制面传输包络字段 `ok`，校验并返回纯 fixture 对象。
pub(super) fn prepare_fixture(mut reply: Value) -> io::Result<Value> {
    let Some(map) = reply.as_object_mut() else {
        return Err(io::Error::other("实例返回的地形快照不是 JSON 对象"));
    };
    map.remove("ok");
    if !map.get("windows").is_some_and(Value::is_array) {
        return Err(io::Error::other("实例返回的地形快照缺少 windows 数组"));
    }
    Ok(reply)
}

fn dump_summary_json(path: &str, fixture: &Value) -> Value {
    let windows = fixture["windows"].as_array().map_or(0, Vec::len);
    let truncated = fixture["truncated"].as_bool().unwrap_or(false);
    json!({
        "ok": true,
        "path": display_path(Path::new(path)),
        "windows": windows,
        "truncated": truncated,
    })
}

fn dump_summary_text(path: &str, fixture: &Value) -> String {
    let windows = fixture["windows"].as_array().map_or(0, Vec::len);
    if fixture["truncated"].as_bool().unwrap_or(false) {
        format!("已导出脱敏地形快照：{path}（{windows} 个窗口，已截断）")
    } else {
        format!("已导出脱敏地形快照：{path}（{windows} 个窗口）")
    }
}

/// 将 fixture 以单行紧凑 JSON 写入目标文件（附行尾 `\n`，确保不超 `sim-windows --file` 读入上限）。
fn write_fixture(path: &str, fixture: &Value) -> io::Result<()> {
    let line = fixture.to_string();
    std::fs::write(path, format!("{line}\n"))
        .map_err(|e| io::Error::new(e.kind(), format!("写不出 --out {path}：{e}")))
}

/// 将单次控制面调用结果落盘或输出到 stdout；写盘失败的 `NotFound` 返回运行失败 1 而非 4。
pub(super) fn emit_dump(
    result: io::Result<Value>,
    out_path: Option<&str>,
    json: bool,
) -> (i32, Option<String>) {
    let reply = match result {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let hint = format!("实例没在跑：{e}");
            if json {
                return (
                    EXIT_NOT_RUNNING,
                    Some(json!({"ok": false, "error": hint}).to_string()),
                );
            }
            eprintln!("voocat: {hint}");
            return (EXIT_NOT_RUNNING, None);
        }
        Err(e) => return (crate::cli::runtime_failure(&e, json), None),
    };
    let fixture = match prepare_fixture(reply) {
        Ok(v) => v,
        Err(e) => return (crate::cli::runtime_failure(&e, json), None),
    };
    match out_path {
        None => (0, Some(fixture.to_string())),
        Some(path) => {
            if let Err(e) = write_fixture(path, &fixture) {
                return (crate::cli::runtime_failure(&e, json), None);
            }
            let out = if json {
                dump_summary_json(path, &fixture).to_string()
            } else {
                dump_summary_text(path, &fixture)
            };
            (0, Some(out))
        }
    }
}

fn dump_svg_from_file(from_path: &str, svg_path: &str, json_mode: bool) -> io::Result<i32> {
    let (_, raw) = super::load_sim_windows_json(Some(from_path), None)?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|e| crate::cli::usage(format!("--from-file 不是合法 JSON：{e}")))?;
    let rendered = super::terrain_svg::render_fixture_svg(&parsed)?;
    if svg_path == "-" {
        print!("{}", rendered.svg);
        return Ok(0);
    }
    if let Err(e) = std::fs::write(svg_path, &rendered.svg)
        .map_err(|e| io::Error::new(e.kind(), format!("写不出 --svg {svg_path}：{e}")))
    {
        return Ok(crate::cli::runtime_failure(&e, json_mode));
    }
    if json_mode {
        println!(
            "{}",
            json!({
                "ok": true,
                "path": display_path(Path::new(svg_path)),
                "windows": rendered.windows,
                "occluders": rendered.occluders,
                "platforms": rendered.platforms,
                "bytes": rendered.svg.len(),
            })
        );
    } else {
        println!(
            "已导出静态 SVG 地形诊断图：{svg_path}（{} 个窗口，{} 个平台）",
            rendered.windows, rendered.platforms
        );
    }
    Ok(0)
}

/// 导出运行中实例的脱敏桌面地形快照（兼容 `sim-windows --file`），或离线将 fixture 转为静态 SVG。
pub fn dump_terrain(opts: &Opts, json: bool) -> io::Result<i32> {
    let from_file = super::terrain_svg::parse_svg_path(opts.get("from-file"), "--from-file")?;
    let svg_out = super::terrain_svg::parse_svg_path(opts.get("svg"), "--svg")?;
    if from_file.is_some() || svg_out.is_some() {
        let (Some(from_path), Some(svg_path)) = (from_file, svg_out) else {
            return Err(crate::cli::usage(
                "用法：voocat dump-terrain --from-file <fixture.json|-> --svg <out.svg|->".into(),
            ));
        };
        if opts.get("out").is_some() || opts.get("id").is_some() {
            return Err(crate::cli::usage(
                "--from-file/--svg 离线模式不能与 --out 或 --id 同用".into(),
            ));
        }
        return dump_svg_from_file(from_path, svg_path, json);
    }
    let out_path = parse_out_path(opts.get("out"))?;
    let (code, stdout) = emit_dump(call(opts, json!({"cmd": "dump-terrain"})), out_path, json);
    if let Some(line) = stdout {
        println!("{line}");
    }
    Ok(code)
}
