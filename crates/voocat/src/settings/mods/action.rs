//! 设置面板 Mod 动作分发与运行时错误缓存清理实现。

use std::path::Path;

use serde_json::Value;
use whisker_mod::BundledMod;
use whisker_platform::settings::{ModAction, ModActionOutcome};

use super::{ModHostSnapshot, import_zip, list_mods, set_disabled, uninstall};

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
