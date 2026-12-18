//! mod 命令：列出与重载运行中实例的 mod；不起实例也能检查一个 mod 目录，给 mod 作者用。
//! `sim-tool` 也在这里：它调的多半是 mod 登记的工具，走的是大模型调用的同一条路。
//! 子模块导航：输出格式化 `format`、离线冒烟测试 `smoke`、脚手架模板 `templates`。

use std::{io, path::PathBuf};

use serde_json::{Value, json};

use crate::cli::Opts;

#[path = "mods/format.rs"]
mod format;
#[path = "mods_smoke.rs"]
mod smoke;
#[path = "mods/templates.rs"]
mod templates;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_list_describes_loaded_and_failed_mods() {
        let value = json!({
            "ok": true,
            "mods": [{"id": "night-owl", "name": "夜猫子", "version": "0.1.0", "tools": 0, "hooks": 0,
                      "timers": 1, "permissions": ["speak", "state"], "disabled": null}],
            "failed": [{"id": "broken", "message": "init.lua 跑不起来：x"}]
        });
        let loaded = describe_mods(&value["mods"]);
        assert!(
            loaded.contains("night-owl 夜猫子 0.1.0：工具 0 钩子 0 定时器 1"),
            "{loaded}"
        );
        assert!(loaded.contains("权限 [speak state]"), "{loaded}");
        assert_eq!(
            describe_failed(&value["failed"]),
            "broken 没装上：init.lua 跑不起来：x"
        );
        // 停用的带着原因。
        let mut stopped = value.clone();
        stopped["mods"][0]["disabled"] = json!("定时器出错：预算用完");
        assert!(describe_mods(&stopped["mods"]).contains("已停用：定时器出错"),);
        // 没装上任何东西时不该冒出 null。条目缺字段、整份是 null 或空数组也一样。
        assert_eq!(describe_mods(&json!(null)), "");
        assert_eq!(describe_mods(&json!([])), "");
        assert_eq!(describe_failed(&json!([])), "");
        let bare = describe_mods(&json!([{}]));
        assert!(!bare.contains("null"), "{bare}");
        assert!(bare.contains("工具 0 钩子 0 定时器 0 权限 []"), "{bare}");
        let checked = describe_check(&json!({"id": "x", "tools": null, "timers": null}));
        assert!(
            checked.contains("钩子 speech 0 个，signal 0 个") && !checked.contains("null"),
            "{checked}"
        );
    }

    #[test]
    fn check_output_names_what_the_mod_registered() {
        let report = json!({
            "id": "polite-cat", "name": "客气猫", "version": "0.1.0",
            "tools": [{"name": "polite-cat__compliment", "description": "夸主人一句"}],
            "hooks": {"speech": 1, "signal": 0},
            "timers": []
        });
        let text = describe_check(&report);
        assert!(text.contains("polite-cat 客气猫 0.1.0 装得上"), "{text}");
        assert!(
            text.contains("工具 polite-cat__compliment：夸主人一句"),
            "{text}"
        );
        assert!(text.contains("钩子 speech 1 个，signal 0 个"), "{text}");
        assert!(!text.contains("定时器"), "{text}");
    }

    #[test]
    fn sim_tool_rejects_bad_args_before_touching_the_instance() {
        // --args 写错了、不是对象、缺名字，都是用法错误，在连实例之前就报出来。
        for args in [
            vec!["--name", "x", "--args", "{oops"],
            vec!["--name", "x", "--args", "7"],
            vec!["--name", "x", "--args", "[1]"],
            vec!["--args", "{}"],
            vec!["--name", " "],
        ] {
            let args: Vec<String> = std::iter::once("sim-tool")
                .chain(args)
                .map(str::to_string)
                .collect();
            assert!(crate::cli::dispatch(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn mod_init_generates_valid_mod_and_schema_parses() {
        let parsed: Value = serde_json::from_str(MOD_SCHEMA_JSON).unwrap();
        assert_eq!(parsed["type"], "object");
        let root = std::env::temp_dir().join(format!("voocat-mod-init-{}", std::process::id()));
        let dir = root.join("hello-cat");
        let _ = std::fs::remove_dir_all(&root);
        let bad_opts = Opts::parse(&["--out", root.to_str().unwrap()], &["out"], &[]).unwrap();
        assert!(init(Some("hello-cat"), &bad_opts, false).is_err());
        let opts = Opts::parse(
            &[
                "--out",
                dir.to_str().unwrap(),
                "--name",
                "测试猫",
                "--author",
                "QA",
            ],
            &["out", "name", "author"],
            &["force"],
        )
        .unwrap();
        assert_eq!(init(Some("hello-cat"), &opts, false).unwrap(), 0);
        let report = whisker_mod::ModHost::check(&dir).unwrap();
        assert_eq!(report["id"], "hello-cat");
        // 非空目录未加 --force 应拒绝覆盖。
        assert!(init(Some("hello-cat"), &opts, false).is_err());

        // v2 pools 零 Lua 模板应通过 ModHost::check 且不生成 init.lua。
        let pools_dir = root.join("my-pools");
        let pools_opts = Opts::parse(
            &[
                "--out",
                pools_dir.to_str().unwrap(),
                "--template",
                "pools",
                "--author",
                "QA",
            ],
            &["out", "name", "author", "template"],
            &["force"],
        )
        .unwrap();
        assert_eq!(init(Some("my-pools"), &pools_opts, false).unwrap(), 0);
        assert!(pools_dir.join("pools.toml").is_file());
        assert!(!pools_dir.join("init.lua").exists());
        let pools_report = whisker_mod::ModHost::check(&pools_dir).unwrap();
        assert_eq!(pools_report["id"], "my-pools");
        assert_eq!(pools_report["api_version"], 2);

        // v2 sprites 零 Lua 模板应通过 ModHost::check，且 assets/idle.png 可解码为 2 帧 16×16。
        let sprites_dir = root.join("my-sprites");
        let sprites_opts = Opts::parse(
            &[
                "--out",
                sprites_dir.to_str().unwrap(),
                "--template",
                "sprites",
            ],
            &["out", "name", "author", "template"],
            &["force"],
        )
        .unwrap();
        assert_eq!(init(Some("my-sprites"), &sprites_opts, false).unwrap(), 0);
        assert!(sprites_dir.join("sprites.toml").is_file());
        assert!(!sprites_dir.join("init.lua").exists());
        let sprites_report = whisker_mod::ModHost::check(&sprites_dir).unwrap();
        assert_eq!(sprites_report["id"], "my-sprites");
        assert_eq!(sprites_report["api_version"], 2);
        let png_bytes = std::fs::read(sprites_dir.join("assets").join("idle.png")).unwrap();
        let strip = whisker_render::sprite_pack::SpriteStrip::from_png_strip(&png_bytes, 2, (0, 0))
            .unwrap();
        assert_eq!(strip.frame_count(), 2);
        assert_eq!(
            (strip.frame_at(0.0).width, strip.frame_at(0.0).height),
            (16, 16)
        );

        // 未知 --template 应返回 InvalidInput（退出码 2）。
        let bad_tpl_dir = root.join("bad-tpl");
        let bad_tpl_opts = Opts::parse(
            &["--out", bad_tpl_dir.to_str().unwrap(), "--template", "nope"],
            &["out", "name", "author", "template"],
            &["force"],
        )
        .unwrap();
        let err = init(Some("bad-tpl"), &bad_tpl_opts, false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{err}");
        assert!(!bad_tpl_dir.exists());

        // 三种模板生成的目录均应通过离线冒烟校验，且 sprites 静态报告包含序列帧摘要。
        for (label, target) in [
            ("lua", &dir),
            ("pools", &pools_dir),
            ("sprites", &sprites_dir),
        ] {
            let smoke_report = smoke::smoke_check_dir(target);
            assert!(
                smoke_report.ok
                    && smoke_report.failures.is_empty()
                    && !smoke_report.disabled_during_smoke,
                "{label} 离线冒烟失败：{smoke_report:?}"
            );
        }
        let (_, static_report) = smoke::check_static(&sprites_dir).unwrap();
        let desc = format::describe_check(&static_report);
        assert!(desc.contains("序列帧 idle（2 帧 @ 4 fps）"), "{desc}");

        let _ = std::fs::remove_dir_all(&root);
    }
}
