//! reminder：手动定时提醒的增删查。改完提醒正在跑的实例重读一遍，没在跑也不报错。

use std::{io, time::SystemTime};

use serde_json::json;
use whisker_core::paths::AppDirs;

use crate::{
    cli::Opts,
    commands::control::call_id,
    reminders::{self, ReminderEntry},
};

fn reminders_path() -> io::Result<std::path::PathBuf> {
    Ok(AppDirs::detect()?.config_dir().join("reminders.json"))
}

fn finish(
    result: io::Result<serde_json::Value>,
    json: bool,
    summary: impl Fn(&serde_json::Value) -> String,
) -> io::Result<i32> {
    match result {
        Ok(value) => {
            if json {
                println!("{value}");
            } else {
                println!("{}", summary(&value));
            }
            Ok(0)
        }
        Err(e) => {
            if json {
                println!("{}", json!({"ok": false, "error": e.to_string()}));
                Ok(1)
            } else {
                Err(e)
            }
        }
    }
}

/// 改动落盘后叫实例重读。实例没在跑、或者是不支持控制通道的平台，都只当没通知到。
fn notify_running(opts: &Opts) {
    let instance = opts.get("instance").unwrap_or("cat-1");
    let _ = call_id(instance, json!({"cmd": "reload-reminders"}));
}

pub fn list(_opts: &Opts, json: bool) -> io::Result<i32> {
    let entries = reminders::load(&reminders_path()?)?;
    let value = json!({
        "ok": true,
        "reminders": entries.iter().map(|e| json!({
            "id": e.id,
            "text": e.text,
            "every_ms": e.every_ms,
            "from": e.from,
            "to": e.to,
        })).collect::<Vec<_>>(),
    });
    finish(Ok(value), json, |v| {
        let list = v["reminders"].as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            "还没有手动提醒。用 voocat reminder add --text 话 --every 45m 加一条。".to_string()
        } else {
            list.iter()
                .map(|e| {
                    format!(
                        "{}  每 {} 分钟  {}{}",
                        e["id"].as_str().unwrap_or("?"),
                        e["every_ms"].as_u64().unwrap_or(0) / 60_000,
                        e["text"].as_str().unwrap_or(""),
                        match (e["from"].as_str(), e["to"].as_str()) {
                            (Some(from), Some(to)) => format!("  限 {from} 到 {to}"),
                            _ => String::new(),
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    })
}

pub fn add(opts: &Opts, json: bool) -> io::Result<i32> {
    let text = opts
        .get("text")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "reminder add 需要 --text"))?;
    let every = opts.get("every").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "reminder add 需要 --every，比如 45m",
        )
    })?;
    let every_ms = reminders::parse_duration(every).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--every 的值不对：{every}，可以写 45m、2h"),
        )
    })?;
    let clock = |name: &str| -> io::Result<Option<String>> {
        match opts.get(name) {
            None => Ok(None),
            Some(text) => reminders::parse_clock(text)
                .map(|_| Some(text.to_string()))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("--{name} 的值不对：{text}，应形如 9:00"),
                    )
                }),
        }
    };
    let (from, to) = (clock("from")?, clock("to")?);
    if from.is_some() != to.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--from 与 --to 要一起给",
        ));
    }
    let path = reminders_path()?;
    let mut entries = reminders::load(&path)?;
    // id 用时间戳的低几位，同一秒内连加两条就再加个序号。
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() % 100_000)
        .unwrap_or(0);
    let mut id = format!("r{stamp}");
    let mut n = 1u32;
    while entries.iter().any(|e| e.id == id) {
        id = format!("r{stamp}-{n}");
        n += 1;
    }
    let entry = ReminderEntry {
        id: id.clone(),
        text: text.to_string(),
        every_ms,
        from,
        to,
    };
    entries.push(entry.clone());
    reminders::save(&path, &entries)?;
    notify_running(opts);
    let value = serde_json::to_value(&entry).map_err(|e| io::Error::other(e.to_string()))?;
    finish(Ok(json!({"ok": true, "added": value})), json, |_| {
        format!("已加提醒 {id}：{text}，每 {} 分钟", every_ms / 60_000)
    })
}

pub fn remove(opts: &Opts, json: bool) -> io::Result<i32> {
    let id = opts
        .get("id")
        .filter(|id| id.starts_with('r'))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "reminder remove 需要 --id"))?;
    let path = reminders_path()?;
    let mut entries = reminders::load(&path)?;
    let before = entries.len();
    entries.retain(|e| e.id != id);
    if entries.len() == before {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("没有编号为 {id} 的提醒"),
        ));
    }
    reminders::save(&path, &entries)?;
    notify_running(opts);
    finish(Ok(json!({"ok": true, "removed": id})), json, |_| {
        format!("已删提醒 {id}")
    })
}
