//! `voocat instance list|start|stop`：列出已知与运行中的实例、拉起新猫或停止指定实例。

use std::io;

use serde_json::json;
use whisker_core::paths::{AppDirs, is_safe_id};

use crate::{
    cli::{Opts, usage},
    commands::default_platform,
};

pub fn list(_opts: &Opts, json_mode: bool) -> io::Result<i32> {
    let dirs = AppDirs::detect()?;
    let items = crate::instances::list_instances(&dirs, None);
    if json_mode {
        let rows: Vec<_> = items
            .iter()
            .map(|item| {
                json!({
                    "id": item.id,
                    "running": item.running,
                })
            })
            .collect();
        println!("{}", json!({ "ok": true, "instances": rows }));
    } else if items.is_empty() {
        println!("还没有实例记录");
    } else {
        for item in &items {
            println!(
                "{}  {}",
                item.id,
                if item.running {
                    "运行中"
                } else {
                    "未运行"
                }
            );
        }
    }
    Ok(0)
}

pub fn start(opts: &Opts, json_mode: bool) -> io::Result<i32> {
    let dirs = AppDirs::detect()?;
    dirs.ensure()?;
    let id = match opts.get("id") {
        Some(given) => {
            if !is_safe_id(given) {
                return Err(usage(format!("id 只能含小写字母、数字与连字符：{given}")));
            }
            given.to_string()
        }
        None => crate::instances::next_instance_id(&dirs, None),
    };
    crate::instances::spawn_instance(&id)?;
    if json_mode {
        println!("{}", json!({ "ok": true, "id": id, "started": true }));
    } else {
        println!("已启动实例 {id}");
    }
    Ok(0)
}

pub fn stop(opts: &Opts, json_mode: bool) -> io::Result<i32> {
    let id = opts
        .get("id")
        .ok_or_else(|| usage("instance stop 需要 --id <实例名>".into()))?;
    if !is_safe_id(id) {
        return Err(usage(format!("id 只能含小写字母、数字与连字符：{id}")));
    }
    let platform = default_platform();
    match crate::instances::stop_instance(platform.as_ref(), id) {
        Ok(()) => {
            if json_mode {
                println!("{}", json!({ "ok": true, "id": id, "stopping": true }));
            } else {
                println!("已通知实例 {id} 退出");
            }
            Ok(0)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if json_mode {
                println!(
                    "{}",
                    json!({ "ok": false, "error": format!("实例 {id} 没有在运行") })
                );
            } else {
                eprintln!("voocat: 实例 {id} 没有在运行");
            }
            Ok(crate::commands::control::EXIT_NOT_RUNNING)
        }
        Err(e) => Err(e),
    }
}
