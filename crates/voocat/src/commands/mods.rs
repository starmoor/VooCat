//! mod 命令：列出与重载运行中实例的 mod；不起实例也能检查一个 mod 目录，给 mod 作者用。
//! `sim-tool` 也在这里：它调的多半是 mod 登记的工具，走的是大模型调用的同一条路。
//! 子模块导航：输出格式化 `format`、离线冒烟测试 `smoke`、脚手架模板 `templates`、单元测试 `tests`。

use std::{io, path::PathBuf};

use serde_json::{Value, json};

use crate::cli::Opts;

#[path = "mods/format.rs"]
mod format;
#[path = "mods_smoke.rs"]
mod smoke;
#[path = "mods/templates.rs"]
mod templates;
#[cfg(test)]
#[path = "mods/tests.rs"]
mod tests;

use format::{describe_check, describe_failed, describe_mods, describe_paused};
#[allow(unused_imports)]
pub use smoke::{SmokeReport, run_check_with_smoke, smoke_check_dir};

/// `voocat mod list`：运行中的实例装了哪些 mod，各自登记了多少工具与钩子，没装上的附原因。
pub fn list(opts: &Opts, json: bool) -> io::Result<i32> {
    crate::commands::control::finish(
        crate::commands::control::call(opts, json!({"cmd": "mod-list"})),
        json,
        |value| {
            let bundled: Vec<&str> = value["bundled"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str())
                .collect();
            let loaded = describe_mods(&value["mods"]);
            let failed = describe_failed(&value["failed"]);
            let paused = describe_paused(&value["paused"], &bundled);
            if loaded.is_empty() && failed.is_empty() && paused.is_empty() {
                "一个 mod 都没有".to_string()
            } else {
                [loaded, failed, paused]
                    .iter()
                    .filter(|part| !part.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        },
    )
}

/// `voocat mod reload`：让实例重新读 mods 目录。新放进去的、改过的、删掉的都跟着变。
pub fn reload(opts: &Opts, json: bool) -> io::Result<i32> {
    crate::commands::control::finish(
        crate::commands::control::call(opts, json!({"cmd": "mod-reload"})),
        json,
        |value| {
            let mut lines = Vec::new();
            for report in value["reports"].as_array().into_iter().flatten() {
                let id = report["id"].as_str().unwrap_or_default();
                if report["ok"] == json!(true) {
                    lines.push(format!("{id} 装上了"));
                } else {
                    lines.push(format!(
                        "{id} 没装上：{}",
                        report["message"].as_str().unwrap_or_default()
                    ));
                }
            }
            if lines.is_empty() {
                "mods 目录里没有 mod".to_string()
            } else {
                lines.join("\n")
            }
        },
    )
}

/// `voocat mod check <目录> [--smoke]`：把这个目录当 mod 装一遍，报出它登记的工具、钩子与定时器；
/// 加 `--smoke` 时在隔离沙箱内跑一遍离线冒烟。不起实例、不联网。装不上或冒烟失败退出码是 1。
pub fn check(dir: Option<&str>, json: bool, smoke: bool) -> io::Result<i32> {
    let Some(dir) = dir else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "mod check 要给一个 mod 目录",
        ));
    };
    match run_check_with_smoke(&PathBuf::from(dir), json, smoke) {
        Ok(code) => Ok(code),
        Err(message) => Ok(crate::cli::runtime_failure(
            &io::Error::other(message),
            false,
        )),
    }
}

/// 嵌入的 `mod.toml` JSON Schema（与 `crates/whisker-mod/src/manifest.rs` 单一真相源同步）。
pub(crate) const MOD_SCHEMA_JSON: &str = include_str!("../../../../docs/mod.schema.json");

/// `voocat mod init <id>`：在目标目录生成可直接通过 `mod check` 的最小 mod 脚手架（`lua` / `pools` / `sprites`）。
pub fn init(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(id) = id else {
        return Err(crate::cli::usage(
            "用法：voocat mod init <id> [--template lua|pools|sprites] [--out 目录] [--name 名称] [--author 作者] [--force]"
                .into(),
        ));
    };
    if !whisker_mod::manifest::is_safe_id(id) {
        return Err(crate::cli::usage(format!(
            "mod id 不合法：{id}（需为小写字母开头、仅含小写字母/数字/连字符，2 到 32 个字符）"
        )));
    }
    let template = templates::Template::parse(opts.get("template"))?;
    let name = opts
        .get("name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(id);
    if name.chars().count() > 40 {
        return Err(crate::cli::usage("--name 最多 40 个字".into()));
    }
    let author = opts.get("author").unwrap_or("").trim();
    let dir = PathBuf::from(opts.get("out").unwrap_or(id));
    if dir.file_name().and_then(|s| s.to_str()) != Some(id) {
        return Err(crate::cli::usage(format!(
            "--out 目录名必须与 mod id {id:?} 一致（例如 .../{id}）"
        )));
    }
    let force = opts.has("force");
    if dir.exists() && !force {
        let non_empty = std::fs::read_dir(&dir)
            .map_err(|e| io::Error::new(e.kind(), format!("读不了目录 {}：{e}", dir.display())))?
            .next()
            .is_some();
        if non_empty {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("目录 {} 已存在且非空，如需覆盖请加 --force", dir.display()),
            ));
        }
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| io::Error::new(e.kind(), format!("建不了目录 {}：{e}", dir.display())))?;
    let files = templates::write(template, &dir, id, name, author)?;
    if json {
        println!(
            "{}",
            json!({
                "ok": true,
                "id": id,
                "template": template.as_str(),
                "dir": whisker_core::paths::display_path(&dir),
                "files": files
            })
        );
    } else {
        println!(
            "已生成 mod 模板（{}）：{}\n文件：{}\n下一步：运行 voocat mod check {}",
            template.as_str(),
            dir.display(),
            files.join("、"),
            dir.display()
        );
    }
    Ok(0)
}

/// `voocat mod schema [--out 路径]`：输出或导出 `mod.toml` JSON Schema（Draft 2020-12）。
pub fn schema(opts: &Opts, json: bool) -> io::Result<i32> {
    if let Some(out) = opts.get("out") {
        std::fs::write(out, MOD_SCHEMA_JSON)?;
        if json {
            println!(
                "{}",
                json!({"ok": true, "path": whisker_core::paths::display_path(std::path::Path::new(out))})
            );
        } else {
            println!("已写出 mod.toml Schema：{out}");
        }
    } else if json {
        let parsed: Value = serde_json::from_str(MOD_SCHEMA_JSON)
            .map_err(|e| io::Error::other(format!("内置 Schema 解析失败：{e}")))?;
        println!("{parsed}");
    } else {
        print!("{MOD_SCHEMA_JSON}");
    }
    Ok(0)
}

/// `voocat sim-tool --name <工具名> [--args JSON]`：测试用，走大模型调用工具的同一条路。
pub fn sim_tool(opts: &Opts, json: bool) -> io::Result<i32> {
    let name = opts
        .get("name")
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-tool 需要 --name"))?;
    let mut request = json!({"cmd": "sim-tool", "name": name});
    if let Some(raw) = opts.get("args") {
        // 写错了是用法错误，退出码 2，与 sim-cursor 的数值选项一致。
        let args: Value = serde_json::from_str(raw)
            .map_err(|_| crate::cli::usage(format!("--args 不是 JSON：{raw}")))?;
        if !args.is_null() && !args.is_object() {
            return Err(crate::cli::usage("--args 要是一个 JSON 对象".into()));
        }
        request["args"] = args;
    }
    crate::commands::control::finish(
        crate::commands::control::call(opts, request),
        json,
        |value| match (value["intents"].as_u64(), value["note"].as_str()) {
            (Some(count), _) => format!("做完了，交出 {count} 件事"),
            (_, Some(note)) => note.to_string(),
            _ => "做完了".to_string(),
        },
    )
}
