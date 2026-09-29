//! mod 命令：列出与重载运行中实例的 mod；不起实例也能检查一个 mod 目录，给 mod 作者用。
//! `sim-tool` 也在这里：它调的多半是 mod 登记的工具，走的是大模型调用的同一条路。

use std::{io, path::PathBuf};

use serde_json::{Value, json};

use crate::cli::Opts;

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

/// `voocat mod check <目录>`：把这个目录当 mod 装一遍，报出它登记的工具、钩子与定时器。
/// 不起实例、不联网，装不上就说清是清单、入口脚本还是沙箱拦的。装不上退出码是 1。
pub fn check(dir: Option<&str>, json: bool) -> io::Result<i32> {
    let Some(dir) = dir else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "mod check 要给一个 mod 目录",
        ));
    };
    let dir = PathBuf::from(dir);
    let found = (|| -> Result<Value, String> {
        let dir =
            std::fs::canonicalize(&dir).map_err(|e| format!("{} 找不到：{e}", dir.display()))?;
        let report = whisker_mod::ModHost::check(&dir)?;
        // 配色包在这里就验：键不认识、颜色写错，作者不用起实例就知道。
        if let Some(look) = report.get("look").filter(|look| !look.is_null()) {
            whisker_render::cat::Look::orange()
                .with_overrides(look)
                .map_err(|error| error.to_string())?;
        }
        Ok(report)
    })();
    match found {
        Ok(report) => {
            if json {
                println!("{report}");
            } else {
                println!("{}", describe_check(&report));
            }
            Ok(0)
        }
        Err(message) => {
            if json {
                println!("{}", json!({"ok": false, "error": message}));
                Ok(1)
            } else {
                // 不是用法错误：目录在、mod 本身有问题。退出码该是 1。
                Ok(crate::cli::runtime_failure(
                    &io::Error::other(message),
                    false,
                ))
            }
        }
    }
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

fn describe_mods(mods: &Value) -> String {
    let Some(list) = mods.as_array() else {
        return String::new();
    };
    list.iter()
        .map(|m| {
            let stopped = m["disabled"]
                .as_str()
                .map(|why| format!("，已停用：{why}"))
                .unwrap_or_default();
            let permissions = m["permissions"]
                .as_array()
                .map(|p| {
                    p.iter()
                        .map(|v| v.as_str().unwrap_or_default())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            // 计数缺了按零打。直接打印 Value 的话缺字段会冒出 null，看着像实例出了问题。
            let count = |key: &str| m[key].as_u64().unwrap_or(0);
            // 随程序发的那份，盘上没有它的目录。
            let origin = if m["bundled"] == json!(true) {
                "内置，"
            } else {
                ""
            };
            format!(
                "{} {} {}：{origin}工具 {} 钩子 {} 定时器 {} 权限 [{}]{}",
                m["id"].as_str().unwrap_or_default(),
                m["name"].as_str().unwrap_or_default(),
                m["version"].as_str().unwrap_or_default(),
                count("tools"),
                count("hooks"),
                count("timers"),
                permissions,
                stopped
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 被记号文件停掉的。内置的注明是内置，不然盘上找不到目录，会让人以为凭空多出来一个。
fn describe_paused(paused: &Value, bundled: &[&str]) -> String {
    paused
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str())
        .map(|id| {
            if bundled.contains(&id) {
                format!("{id}：已停用，内置")
            } else {
                format!("{id}：已停用")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn describe_failed(failed: &Value) -> String {
    failed
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            format!(
                "{} 没装上：{}",
                f["id"].as_str().unwrap_or_default(),
                f["message"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn describe_check(report: &Value) -> String {
    let mut lines = vec![format!(
        "{} {} {} 装得上",
        report["id"].as_str().unwrap_or_default(),
        report["name"].as_str().unwrap_or_default(),
        report["version"].as_str().unwrap_or_default()
    )];
    for tool in report["tools"].as_array().into_iter().flatten() {
        lines.push(format!(
            "工具 {}：{}",
            tool["name"].as_str().unwrap_or_default(),
            tool["description"].as_str().unwrap_or_default()
        ));
    }
    let hooks = |key: &str| report["hooks"][key].as_u64().unwrap_or(0);
    lines.push(format!(
        "钩子 speech {} 个，signal {} 个",
        hooks("speech"),
        hooks("signal")
    ));
    if let Some(look) = report["look"].as_object() {
        lines.push(format!("配色 {} 项", look.len()));
    }
    let timers: Vec<String> = report["timers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| t.to_string())
        .collect();
    if !timers.is_empty() {
        lines.push(format!("定时器 {} 分钟", timers.join("、")));
    }
    lines.join("\n")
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
}
