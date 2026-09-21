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

/// 改动落盘后叫实例重读的结果。通知成不成都不影响退出码：改动已经落盘了。
enum Notified {
    /// 实例重读完了，新提醒马上生效。
    Reloaded,
    /// 实例没在跑，下次启动时才读。常态，不算错。
    NotRunning,
    /// 实例在跑却没通知到，它还按旧提醒表说话。要带回给调用方，否则命令行报成功，事后查不出原因。
    Failed(String),
}

impl Notified {
    /// JSON 里 `notified` 的值。
    fn as_str(&self) -> &'static str {
        match self {
            Notified::Reloaded => "reloaded",
            Notified::NotRunning => "not_running",
            Notified::Failed(_) => "failed",
        }
    }

    /// 文本输出后面跟的那半句。
    fn hint(&self) -> String {
        match self {
            Notified::Reloaded => "，实例已重读".to_string(),
            Notified::NotRunning => "，实例没在跑，下次启动时读入".to_string(),
            Notified::Failed(e) => format!("，但没通知到实例：{e}，重启实例后生效"),
        }
    }
}

/// 改动落盘后叫实例重读。找不到控制通道就是没在跑，别的失败都带回去。
fn notify_running(opts: &Opts) -> Notified {
    let instance = opts.get("instance").unwrap_or("cat-1");
    match call_id(instance, json!({"cmd": "reload-reminders"})) {
        Ok(_) => Notified::Reloaded,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Notified::NotRunning,
        Err(e) => Notified::Failed(e.to_string()),
    }
}

/// 把通知结果并进回复：JSON 里是 `notified`，出错时再带 `notify_error`；文本里在后面补一句。
fn note_notify(mut value: serde_json::Value, notified: &Notified) -> (serde_json::Value, String) {
    value["notified"] = json!(notified.as_str());
    if let Notified::Failed(e) = notified {
        value["notify_error"] = json!(e);
    }
    (value, notified.hint())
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
    let notified = notify_running(opts);
    let value = serde_json::to_value(&entry).map_err(|e| io::Error::other(e.to_string()))?;
    let (value, hint) = note_notify(json!({"ok": true, "added": value}), &notified);
    finish(Ok(value), json, |_| {
        format!("已加提醒 {id}：{text}，每 {} 分钟{hint}", every_ms / 60_000)
    })
}

pub fn remove(opts: &Opts, json: bool) -> io::Result<i32> {
    let id = opts.get("id").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "reminder remove 需要 --id，是提醒编号，形如 r123",
        )
    })?;
    // 别的命令里 --id 是实例，这里极易混。提醒编号一律以 r 开头，不是就指路，不报“没有这条提醒”。
    if !id.starts_with('r') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--id 是提醒编号，形如 r123，不是实例：{id}；要选实例用 --instance"),
        ));
    }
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
    let notified = notify_running(opts);
    let (value, hint) = note_notify(json!({"ok": true, "removed": id}), &notified);
    finish(Ok(value), json, |_| format!("已删提醒 {id}{hint}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_result_is_spelled_out() {
        // 没在跑不算错，但要说清楚提醒要等下次启动才读。
        let (value, hint) = note_notify(json!({"ok": true}), &Notified::NotRunning);
        assert_eq!(value["notified"], "not_running");
        assert!(value.get("notify_error").is_none());
        assert!(hint.contains("没在跑"), "{hint}");
        // 没通知到要带原因，不然命令行报了成功，猫却一直按旧提醒表说话。
        let (value, hint) = note_notify(json!({"ok": true}), &Notified::Failed("超时".into()));
        assert_eq!(value["notified"], "failed");
        assert_eq!(value["notify_error"], "超时");
        assert!(hint.contains("超时") && hint.contains("重启实例"), "{hint}");
        let (_, hint) = note_notify(json!({}), &Notified::Reloaded);
        assert!(hint.contains("已重读"), "{hint}");
    }
}
