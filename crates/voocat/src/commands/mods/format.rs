//! `voocat mod list/check` 的人类可读输出格式化函数。

use serde_json::{Value, json};

pub(super) fn describe_mods(mods: &Value) -> String {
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
pub(super) fn describe_paused(paused: &Value, bundled: &[&str]) -> String {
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

pub(super) fn describe_failed(failed: &Value) -> String {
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

pub(super) fn describe_check(report: &Value) -> String {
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
    let sprites: Vec<String> = report["sprites"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            format!(
                "{}（{} 帧 @ {} fps）",
                s["key"].as_str().unwrap_or_default(),
                s["frames"].as_u64().unwrap_or(0),
                s["fps"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    if !sprites.is_empty() {
        lines.push(format!("序列帧 {}", sprites.join("、")));
    }
    lines.join("\n")
}
