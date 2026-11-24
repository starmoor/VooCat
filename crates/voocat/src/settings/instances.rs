//! 设置面板多实例管理辅助：实例猫名读写、目录清理与异步停止/删除。

use std::io;

use whisker_core::paths::AppDirs;
use whisker_platform::platform::Platform;

use super::atomic_write;

/// 读取指定实例 `instances/<id>/config/persona.toml` 中的猫名；无独立配置时对当前实例回退内存名。
pub fn load_instance_cat_name(
    dirs: &AppDirs,
    id: &str,
    fallback_self_name: Option<&str>,
) -> String {
    if !whisker_core::paths::is_safe_id(id) {
        return String::new();
    }
    let path = dirs.instance_dir(id).join("config").join("persona.toml");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(table) = text.parse::<toml::Table>()
        && let Some(name) = table.get("name").and_then(toml::Value::as_str)
    {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    fallback_self_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// 汇总设置面板「实例管理」需要的 `(instance_id, cat_name)` 映射。
pub fn collect_instance_names(
    dirs: &AppDirs,
    instances: &[whisker_platform::settings::InstanceView],
    self_id: &str,
    self_name: &str,
) -> Vec<(String, String)> {
    instances
        .iter()
        .map(|it| {
            let fallback = (it.id == self_id).then_some(self_name);
            let name = load_instance_cat_name(dirs, &it.id, fallback);
            (it.id.clone(), name)
        })
        .collect()
}

/// 原子更新指定实例 `instances/<id>/config/persona.toml` 的 `name`（保留 `traits`）；
/// 修改当前实例时同步写入全局 `config/persona.toml` 以与启动加载保持一致。
pub fn save_instance_cat_name(
    dirs: &AppDirs,
    id: &str,
    name: &str,
    is_self: bool,
) -> io::Result<()> {
    if !whisker_core::paths::is_safe_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "非法实例 ID"));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "猫名不能为空"));
    }
    let path = dirs.instance_dir(id).join("config").join("persona.toml");
    let mut table = match std::fs::read_to_string(&path) {
        Ok(text) => text.parse::<toml::Table>().unwrap_or_default(),
        Err(_) => toml::Table::new(),
    };
    table.insert("name".into(), toml::Value::String(trimmed.to_string()));
    let body = toml::to_string_pretty(&table)
        .map_err(|e| io::Error::other(format!("序列化实例 persona.toml 失败：{e}")))?;
    atomic_write(&path, body.as_bytes())?;
    if is_self {
        crate::onboard::save_name(dirs, trimmed)?;
    }
    Ok(())
}

/// 删除指定实例的档案目录与同伴心跳；若全部实例均已清空则移除开箱进度标记。
pub fn remove_instance_dir(dirs: &AppDirs, id: &str) -> io::Result<()> {
    if !whisker_core::paths::is_safe_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "非法实例 ID"));
    }
    let dir = dirs.instance_dir(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    let _ = std::fs::remove_file(dirs.shared_dir().join("peers").join(format!("{id}.json")));
    let any_left = std::fs::read_dir(dirs.home.join("instances"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            e.path().is_dir()
                && e.file_name()
                    .to_str()
                    .is_some_and(whisker_core::paths::is_safe_id)
        });
    if !any_left {
        let _ = std::fs::remove_file(dirs.config_dir().join("onboard.json"));
    }
    Ok(())
}

/// 异步执行跨实例停止与目录删除操作，避免阻塞设置面板关闭后的 UI 主循环。
pub fn spawn_peer_ops(
    platform: &std::sync::Arc<dyn Platform>,
    dirs: &AppDirs,
    stop_peers: Vec<String>,
    del_peers: Vec<String>,
) {
    if stop_peers.is_empty() && del_peers.is_empty() {
        return;
    }
    let (platform, dirs) = (std::sync::Arc::clone(platform), dirs.clone());
    let _ = std::thread::Builder::new()
        .name("voocat-peer-ops".into())
        .spawn(move || {
            for id in stop_peers {
                let _ = crate::instances::stop_instance(platform.as_ref(), &id);
            }
            for id in del_peers {
                let _ = crate::instances::stop_instance(platform.as_ref(), &id);
                for _ in 0..5 {
                    if remove_instance_dir(&dirs, &id).is_ok() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            }
        });
}
