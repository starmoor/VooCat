//! 多实例管理：列出已知与运行中的猫、分配新编号、拉起新实例与通过控制管道停止实例。

use std::{
    collections::BTreeSet,
    io,
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use whisker_core::paths::{AppDirs, is_safe_id};
use whisker_platform::{platform::Platform, settings::InstanceView};

/// 同伴在场心跳文件超过这个时长没更新，视为未运行（与 R7 peers.rs 保持一致）。
const PEER_FRESH_MS: u64 = 10_000;

/// 汇总已知实例列表：`instances/` 目录、`shared/peers/` 活跃心跳与当前实例合并排序。
pub fn list_instances(dirs: &AppDirs, current_id: Option<&str>) -> Vec<InstanceView> {
    let mut known = BTreeSet::new();
    if let Some(id) = current_id
        && is_safe_id(id)
    {
        known.insert(id.to_string());
    }
    let instances_dir = dirs.home.join("instances");
    if let Ok(entries) = std::fs::read_dir(&instances_dir) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            if let Some(name) = entry.file_name().to_str()
                && is_safe_id(name)
            {
                known.insert(name.to_string());
            }
        }
    }
    let running = running_peer_ids(dirs);
    for id in &running {
        known.insert(id.clone());
    }
    known
        .into_iter()
        .map(|id| {
            let is_self = current_id == Some(id.as_str());
            let is_running = is_self || running.contains(&id);
            InstanceView {
                id,
                running: is_running,
                is_self,
            }
        })
        .collect()
}

/// 扫描 `shared/peers/*.json` 找出仍在心跳期内的实例 id。
fn running_peer_ids(dirs: &AppDirs) -> BTreeSet<String> {
    let mut active = BTreeSet::new();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let peers_dir = dirs.shared_dir().join("peers");
    let Ok(entries) = std::fs::read_dir(&peers_dir) else {
        return active;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(id) = val.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(updated_ms) = val.get("updated_ms").and_then(|v| v.as_u64()) else {
            continue;
        };
        if is_safe_id(id) && now_ms.saturating_sub(updated_ms) <= PEER_FRESH_MS {
            active.insert(id.to_string());
        }
    }
    active
}

/// 分配下一个可用的 `cat-N` 编号，跳过所有已知和运行中的实例。
pub fn next_instance_id(dirs: &AppDirs, current_id: Option<&str>) -> String {
    let existing: BTreeSet<String> = list_instances(dirs, current_id)
        .into_iter()
        .map(|item| item.id)
        .collect();
    for n in 1u32..10_000 {
        let candidate = format!("cat-{n}");
        if !existing.contains(&candidate) {
            return candidate;
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() % 100_000)
        .unwrap_or(1);
    format!("cat-{stamp}")
}

/// 独立拉起一只新的 VooCat 实例进程。
pub fn spawn_instance(id: &str) -> io::Result<()> {
    if !is_safe_id(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("id 只能含小写字母、数字与连字符：{id}"),
        ));
    }
    let exe = std::env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.args(["run", "--id", id])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Win32 规定 CREATE_NO_WINDOW 与 DETACHED_PROCESS 互斥，不能同时传。
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _child = cmd.spawn()?;
    // 稍作让步但不阻塞等待，子进程独立运行。
    let _ = Duration::ZERO;
    Ok(())
}

/// 通过控制管道请求停止指定实例。
pub fn stop_instance(platform: &dyn Platform, id: &str) -> io::Result<()> {
    if !is_safe_id(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("id 只能含小写字母、数字与连字符：{id}"),
        ));
    }
    let req = serde_json::json!({ "cmd": "stop", "reason": "实例管理停止" }).to_string();
    let reply = platform.control_request(id, &req)?;
    let parsed: serde_json::Value = serde_json::from_str(&reply)
        .map_err(|e| io::Error::other(format!("停止实例回包不是 JSON：{e}")))?;
    if parsed.get("ok") == Some(&serde_json::Value::Bool(true)) {
        Ok(())
    } else {
        let msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("停止实例失败");
        Err(io::Error::other(msg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dirs(tag: &str) -> AppDirs {
        let dir = std::env::temp_dir().join(format!("voocat-inst-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir };
        dirs.ensure().unwrap();
        dirs
    }

    #[test]
    fn lists_known_and_fresh_running_instances() {
        let dirs = temp_dirs("list");
        std::fs::create_dir_all(dirs.instance_dir("cat-1")).unwrap();
        std::fs::create_dir_all(dirs.instance_dir("cat-2")).unwrap();
        let peers_dir = dirs.shared_dir().join("peers");
        std::fs::create_dir_all(&peers_dir).unwrap();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        std::fs::write(
            peers_dir.join("cat-2.json"),
            serde_json::json!({"id": "cat-2", "updated_ms": now_ms}).to_string(),
        )
        .unwrap();
        std::fs::write(
            peers_dir.join("cat-3.json"),
            serde_json::json!({"id": "cat-3", "updated_ms": now_ms.saturating_sub(60_000)})
                .to_string(),
        )
        .unwrap();

        let list = list_instances(&dirs, Some("cat-1"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "cat-1");
        assert!(list[0].is_self && list[0].running);
        assert_eq!(list[1].id, "cat-2");
        assert!(!list[1].is_self && list[1].running);

        let next = next_instance_id(&dirs, Some("cat-1"));
        assert_eq!(next, "cat-3");
        let _ = std::fs::remove_dir_all(&dirs.home);
    }

    #[test]
    fn next_id_starts_at_cat_1_when_empty() {
        let dirs = temp_dirs("empty");
        assert_eq!(next_instance_id(&dirs, None), "cat-1");
        let _ = std::fs::remove_dir_all(&dirs.home);
    }
}
