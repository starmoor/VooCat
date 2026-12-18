//! llm：探活与看配置。chat：跟猫说一句话，回答出现在猫的气泡与日志里。

use std::{io, time::Instant};

use serde_json::json;
use whisker_core::paths::AppDirs;

use crate::cli::Opts;

/// 探活：读配置，发一句最短的话，报告耗时与结果。
pub fn ping(json: bool) -> io::Result<i32> {
    let dirs = AppDirs::detect()?;
    let outcome = (|| -> Result<(String, String), String> {
        let llm = match crate::llm_config::choose(&dirs).map_err(|e| e.to_string())? {
            crate::llm_config::Choice::Ready(llm) => llm,
            crate::llm_config::Choice::Disabled => {
                return Err("llm.toml 里 enabled = false，大模型是关着的".to_string());
            }
            crate::llm_config::Choice::Missing => {
                return Err(
                    "没配大模型：写 config/llm.toml，或设环境变量 DEEPSEEK_API_KEY、ZHIPU_API_KEY"
                        .to_string(),
                );
            }
        };
        let client = whisker_llm::Client::new(std::time::Duration::from_secs(30))
            .map_err(|e| e.to_string())?;
        let started = Instant::now();
        let result = client.ping(&llm.provider).map_err(|e| e.to_string())?;
        Ok((
            llm.describe(),
            format!(
                "{} 毫秒，回复 {:?}",
                started.elapsed().as_millis(),
                result.content
            ),
        ))
    })();
    match outcome {
        Ok((what, detail)) => {
            if json {
                println!("{}", json!({"ok": true, "llm": what, "detail": detail}));
            } else {
                println!("{what} 通了，{detail}");
            }
            Ok(0)
        }
        Err(message) => {
            if json {
                println!("{}", json!({"ok": false, "error": message}));
                Ok(1)
            } else {
                Err(io::Error::other(message))
            }
        }
    }
}

/// 把一句话转告猫。大模型慢慢想，回答出现在气泡与日志的 `say` 行里。
pub fn chat(opts: &Opts, json: bool) -> io::Result<i32> {
    let text = opts
        .get("text")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "chat 需要 --text"))?;
    // 空话是用法错误，在连实例之前就报出来，退出码才是 2，实例没在跑时也不会误报成 4。
    if text.trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "chat 的 --text 不能是空的",
        ));
    }
    // 超长同样在连实例之前拦下，退出码才是 2。上限与实例那边是同一个常量。
    if text.chars().count() > crate::runtime::MAX_CHAT_CHARS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "chat 的 --text 最多 {} 个字",
                crate::runtime::MAX_CHAT_CHARS
            ),
        ));
    }
    crate::commands::control::finish(
        crate::commands::control::call(opts, json!({"cmd": "chat", "text": text})),
        json,
        |v| {
            if v["queued"] == json!(true) {
                "已转告，回答会出现在猫的气泡里".to_string()
            } else {
                "已转告".to_string()
            }
        },
    )
}
