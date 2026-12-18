//! 设置面板 Mod 加载列表的读取、启用/禁用、重载校验、安全卸载与 `.zip` 导入辅助。

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read as _,
    path::Path,
};

use serde_json::Value;
use whisker_mod::{BundledMod, DISABLED_SUFFIX, Manifest, ModHost, manifest::is_safe_id};
use whisker_platform::settings::{ModAction, ModActionOutcome, ModEntryView};

/// 与 `commands::pack::MAX_ARCHIVE_BYTES` 对齐的 `.zip` 读取上限（64 MiB）。
const MAX_ZIP_BYTES: u64 = 64 * 1024 * 1024;

/// 从运行中 `ModHost` 拍取的轻量只读快照，供设置面板模态打开期间展示并复用。
#[derive(Debug, Clone, Default)]
pub struct ModHostSnapshot {
    pub bundled_ids: Vec<String>,
    pub summary: Value,
}

#[derive(Default)]
struct RuntimeMeta {
    name: Option<String>,
    version: Option<String>,
    error: Option<String>,
}

fn parse_runtime_meta(summary: &Value) -> (BTreeMap<String, RuntimeMeta>, BTreeSet<String>) {
    let mut map: BTreeMap<String, RuntimeMeta> = BTreeMap::new();
    let mut bundled = BTreeSet::new();
    for id in summary["bundled"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        bundled.insert(id.to_string());
    }
    for item in summary["mods"].as_array().into_iter().flatten() {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        let entry = map.entry(id.to_string()).or_default();
        entry.name = item["name"].as_str().map(str::to_string);
        entry.version = item["version"].as_str().map(str::to_string);
        entry.error = item["disabled"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if item["bundled"].as_bool() == Some(true) {
            bundled.insert(id.to_string());
        }
    }
    for item in summary["failed"].as_array().into_iter().flatten() {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        let msg = item["message"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("加载失败")
            .to_string();
        map.entry(id.to_string()).or_default().error = Some(msg);
    }
    (map, bundled)
}

fn bundled_manifest_meta(bundled: &[BundledMod]) -> BTreeMap<&'static str, (String, String)> {
    let mut out = BTreeMap::new();
    for item in bundled {
        if let Ok(m) = Manifest::parse(item.manifest) {
            out.insert(item.id, (m.name, m.version));
        }
    }
    out
}

/// 枚举内置与外部 Mod 列表（含名称、版本、来源、启用/停用/异常状态）。
/// `verify_disk` 为 `true` 时对未停用的外部目录调用 `ModHost::check` 重新校验。
pub fn list_mods(
    mods_dir: &Path,
    snapshot: &ModHostSnapshot,
    bundled_catalog: &[BundledMod],
    verify_disk: bool,
) -> Vec<ModEntryView> {
    let (runtime_meta, mut bundled_set) = parse_runtime_meta(&snapshot.summary);
    for id in &snapshot.bundled_ids {
        bundled_set.insert(id.clone());
    }
    let catalog_meta = bundled_manifest_meta(bundled_catalog);

    let mut disk_dirs: BTreeSet<String> = BTreeSet::new();
    let mut disabled_set: BTreeSet<String> = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(mods_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.starts_with('.') || name == "__MACOSX" {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.file_type().is_dir() {
                disk_dirs.insert(name.to_string());
            } else if let Some(id) = name.strip_suffix(DISABLED_SUFFIX)
                && !id.is_empty()
            {
                disabled_set.insert(id.to_string());
            }
        }
    }

    let mut all_ids: BTreeSet<String> = BTreeSet::new();
    all_ids.extend(bundled_set.iter().cloned());
    all_ids.extend(disk_dirs.iter().cloned());

    let mut entries = Vec::with_capacity(all_ids.len());
    for id in all_ids {
        let is_bundled = bundled_set.contains(&id);
        let is_paused = disabled_set.contains(&id);
        let rt = runtime_meta.get(&id);
        let dir = mods_dir.join(&id);
        let mut name = String::new();
        let mut version = String::new();
        let mut error = if is_paused {
            None
        } else {
            rt.and_then(|m| m.error.clone())
        };

        if disk_dirs.contains(&id) {
            match whisker_mod::manifest::load(&dir) {
                Ok(m) => {
                    name = m.name;
                    version = m.version;
                    if verify_disk && !is_paused {
                        error = ModHost::check(&dir).err();
                    }
                }
                Err(e) => {
                    if !is_paused {
                        error = Some(e.to_string());
                    }
                }
            }
        }
        if name.is_empty() {
            if let Some(n) = rt.and_then(|m| m.name.as_deref()) {
                name = n.to_string();
            } else if let Some((n, _)) = catalog_meta.get(id.as_str()) {
                name = n.clone();
            }
        }
        if version.is_empty() {
            if let Some(v) = rt.and_then(|m| m.version.as_deref()) {
                version = v.to_string();
            } else if let Some((_, v)) = catalog_meta.get(id.as_str()) {
                version = v.clone();
            }
        }

        let enabled = !is_paused && error.is_none();
        entries.push(ModEntryView {
            id,
            name,
            version,
            bundled: is_bundled,
            enabled,
            error,
        });
    }

    entries.sort_by(|a, b| b.bundled.cmp(&a.bundled).then_with(|| a.id.cmp(&b.id)));
    entries
}

/// 校验 Mod ID 是否可安全用于路径拼接（拒绝空串、路径分隔符、`..`、绝对路径与非法字符）。
pub fn validate_mod_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || Path::new(id).is_absolute()
        || !is_safe_id(id)
    {
        return Err(format!("Mod ID 不合法：{id}"));
    }
    Ok(())
}

/// 启用或禁用指定 Mod（内置与外部均通过 `ModHost::set_disabled` 管理 `.disabled` 标记）。
pub fn set_disabled(mods_dir: &Path, id: &str, disabled: bool) -> Result<(), String> {
    validate_mod_id(id)?;
    ModHost::set_disabled(mods_dir, id, disabled)
        .map_err(|e| format!("更新 Mod {id} 状态失败：{e}"))
}

/// 安全卸载外部 Mod：拒绝内置 Mod、非法 ID 与符号链接；删除目录后清理已知启用记录与残留停用标记。
pub fn uninstall(mods_dir: &Path, id: &str, bundled_ids: &[String]) -> Result<(), String> {
    validate_mod_id(id)?;
    if bundled_ids.iter().any(|b| b == id) {
        return Err(format!("内置 Mod「{id}」不允许卸载，可选择禁用"));
    }
    let target = mods_dir.join(id);
    let meta = fs::symlink_metadata(&target).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("找不到外部 Mod「{id}」，可能已移除")
        } else {
            format!("读取 Mod「{id}」目录失败：{e}")
        }
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!("拒绝卸载符号链接：{id}"));
    }
    if !meta.file_type().is_dir() {
        return Err(format!("目标「{id}」不是 Mod 目录"));
    }
    fs::remove_dir_all(&target).map_err(|e| format!("删除 Mod「{id}」目录失败：{e}"))?;
    ModHost::forget_known_enabled(mods_dir, id)
        .map_err(|e| format!("清理 Mod「{id}」已知启用记录失败：{e}"))?;
    ModHost::set_disabled(mods_dir, id, false)
        .map_err(|e| format!("清理 Mod「{id}」停用标记失败：{e}"))?;
    Ok(())
}

/// 读取本地 `.zip` 并复用 `commands::pack::install` 导入；同 ID 冲突且未指定覆盖时返回 `Ok(Err(msg))`。
pub fn import_zip(
    mods_dir: &Path,
    zip_path: &Path,
    force: bool,
) -> Result<Result<crate::commands::pack::Installed, String>, String> {
    let meta = fs::metadata(zip_path).map_err(|e| format!("无法读取压缩包：{e}"))?;
    if !meta.is_file() {
        return Err("所选路径不是普通文件".to_string());
    }
    if meta.len() > MAX_ZIP_BYTES {
        return Err(format!(
            "Mod 压缩包超过上限（最多 {} MiB）",
            MAX_ZIP_BYTES / 1024 / 1024
        ));
    }
    let file = fs::File::open(zip_path).map_err(|e| format!("无法打开压缩包：{e}"))?;
    let mut bytes = Vec::with_capacity(meta.len().min(MAX_ZIP_BYTES) as usize);
    file.take(MAX_ZIP_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取压缩包失败：{e}"))?;
    if bytes.len() as u64 > MAX_ZIP_BYTES {
        return Err(format!(
            "Mod 压缩包超过上限（最多 {} MiB）",
            MAX_ZIP_BYTES / 1024 / 1024
        ));
    }
    match crate::commands::pack::install(mods_dir, &bytes, force) {
        Ok(installed) => Ok(Ok(installed)),
        Err(msg) if !force && msg.contains("已经装着") => Ok(Err(msg)),
        Err(msg) => Err(msg),
    }
}

/// 执行单次设置面板 `ModAction`，返回刷新后的 Mod 列表与提示消息；同时更新快照缓存并标明是否需重载运行态。
pub fn handle_action(
    mods_dir: &Path,
    snapshot: &mut ModHostSnapshot,
    bundled_catalog: &[BundledMod],
    action: ModAction,
) -> Result<(ModActionOutcome, bool), String> {
    match action {
        ModAction::List => {
            let mods = list_mods(mods_dir, snapshot, bundled_catalog, false);
            let count = mods.len();
            Ok((
                ModActionOutcome {
                    mods,
                    message: format!("共 {count} 个 Mod"),
                    conflict: false,
                },
                false,
            ))
        }
        ModAction::SetDisabled { id, disabled } => {
            set_disabled(mods_dir, &id, disabled)?;
            clear_runtime_error(&mut snapshot.summary, &id);
            let mods = list_mods(mods_dir, snapshot, bundled_catalog, !disabled);
            let verb = if disabled { "已禁用" } else { "已启用" };
            Ok((
                ModActionOutcome {
                    mods,
                    message: format!("{verb} {id}（关闭设置后同步生效）"),
                    conflict: false,
                },
                true,
            ))
        }
        ModAction::Reload => {
            snapshot.summary = serde_json::json!({ "bundled": snapshot.bundled_ids });
            let mods = list_mods(mods_dir, snapshot, bundled_catalog, true);
            let failed = mods.iter().filter(|m| m.error.is_some()).count();
            let message = if failed == 0 {
                format!("已重新检查 {} 个 Mod（关闭设置后同步生效）", mods.len())
            } else {
                format!("已重新检查 {} 个 Mod，其中 {failed} 个异常", mods.len())
            };
            Ok((
                ModActionOutcome {
                    mods,
                    message,
                    conflict: false,
                },
                true,
            ))
        }
        ModAction::Uninstall { id } => {
            uninstall(mods_dir, &id, &snapshot.bundled_ids)?;
            clear_runtime_error(&mut snapshot.summary, &id);
            let mods = list_mods(mods_dir, snapshot, bundled_catalog, false);
            Ok((
                ModActionOutcome {
                    mods,
                    message: format!("已卸载 {id}（关闭设置后同步生效）"),
                    conflict: false,
                },
                true,
            ))
        }
        ModAction::Import { zip_path, force } => {
            match import_zip(mods_dir, Path::new(&zip_path), force)? {
                Ok(installed) => {
                    clear_runtime_error(&mut snapshot.summary, &installed.id);
                    let mods = list_mods(mods_dir, snapshot, bundled_catalog, true);
                    let mut message = format!(
                        "已导入 {} {}（关闭设置后同步生效）",
                        installed.id, installed.version
                    );
                    if let Some(warn) = installed.warning {
                        message.push_str(&format!("；提示：{warn}"));
                    }
                    Ok((
                        ModActionOutcome {
                            mods,
                            message,
                            conflict: false,
                        },
                        true,
                    ))
                }
                Err(conflict_msg) => {
                    let mods = list_mods(mods_dir, snapshot, bundled_catalog, false);
                    Ok((
                        ModActionOutcome {
                            mods,
                            message: conflict_msg,
                            conflict: true,
                        },
                        false,
                    ))
                }
            }
        }
    }
}

fn clear_runtime_error(summary: &mut Value, id: &str) {
    if let Some(failed) = summary.get_mut("failed").and_then(Value::as_array_mut) {
        failed.retain(|item| item["id"].as_str() != Some(id));
    }
    if let Some(mods) = summary.get_mut("mods").and_then(Value::as_array_mut) {
        for item in mods {
            if item["id"].as_str() == Some(id) {
                item["disabled"] = Value::Null;
            }
        }
    }
}
