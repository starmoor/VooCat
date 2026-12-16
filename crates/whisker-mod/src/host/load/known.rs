//! 记录已知已启用的外部（非内置）mod 列表，用于在外部目录被手动移除时发出一次性告警。

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};

use crate::manifest::is_safe_id;

/// 保存在 mods 根目录下的隐藏记录文件名（点开头，会被加载器自动忽略）。
pub(super) const KNOWN_ENABLED_FILE: &str = ".known-enabled-mods.json";
/// 持久化格式版本号。
const SCHEMA_VERSION: u32 = 1;
/// 记录文件大小上限（64 KiB），防止异常文件占用内存。
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// 最多记录的已知外部 mod 数量。
const MAX_KNOWN_IDS: usize = 256;

#[derive(Debug, Default, Serialize, Deserialize)]
struct KnownEnabledStore {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    ids: Vec<String>,
}

/// 同步当前已启用外部 mod 列表，返回“上次已启用、本次目录已消失且无 `.disabled` 记号”的 mod id 列表。
pub(super) fn sync_known_enabled(
    mods_root: &Path,
    loaded_external_ids: &[String],
    paused_ids: &[String],
) -> io::Result<Vec<String>> {
    if mods_root.as_os_str().is_empty() || !mods_root.is_dir() {
        return Ok(Vec::new());
    }
    let file = mods_root.join(KNOWN_ENABLED_FILE);
    ensure_not_symlink(&file)?;
    let (had_file, previous) = load_previous(&file);

    let paused: BTreeSet<&str> = paused_ids.iter().map(String::as_str).collect();
    let mut next: BTreeSet<String> = BTreeSet::new();
    for id in loaded_external_ids {
        if is_safe_id(id) && !paused.contains(id.as_str()) {
            next.insert(id.clone());
        }
    }

    let mut missing = Vec::new();
    for id in &previous {
        if next.contains(id) || paused.contains(id.as_str()) {
            continue;
        }
        if is_existing_real_dir(&mods_root.join(id)) {
            // 目录仍在（例如本次因脚本错误未装上），保留记录且不误报被删。
            next.insert(id.clone());
        } else {
            missing.push(id.clone());
        }
    }

    while next.len() > MAX_KNOWN_IDS {
        let _ = next.pop_last();
    }

    if !had_file && next.is_empty() {
        return Ok(missing);
    }
    if had_file && next == previous {
        return Ok(missing);
    }

    save_known(&file, &next)?;
    Ok(missing)
}

/// 从已知已启用外部 mod 列表中移除指定 id，供正常卸载流程调用以避免后续误报。
pub(super) fn forget_known_enabled(mods_root: &Path, id: &str) -> io::Result<()> {
    if !is_safe_id(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("mod 的 id 不合规：{id}"),
        ));
    }
    if mods_root.as_os_str().is_empty() || !mods_root.is_dir() {
        return Ok(());
    }
    let file = mods_root.join(KNOWN_ENABLED_FILE);
    ensure_not_symlink(&file)?;
    let (had_file, mut previous) = load_previous(&file);
    if !had_file || !previous.remove(id) {
        return Ok(());
    }
    save_known(&file, &previous)
}

fn is_existing_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_dir())
}

fn ensure_not_symlink(file: &Path) -> io::Result<()> {
    match fs::symlink_metadata(file) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "拒绝操作符号链接形式的已知 mod 记录",
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn load_previous(file: &Path) -> (bool, BTreeSet<String>) {
    let Ok(meta) = fs::symlink_metadata(file) else {
        return (false, BTreeSet::new());
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return (false, BTreeSet::new());
    }
    let Ok(bytes) = fs::read(file) else {
        return (false, BTreeSet::new());
    };
    let Ok(store) = serde_json::from_slice::<KnownEnabledStore>(&bytes) else {
        return (false, BTreeSet::new());
    };
    if store.version != SCHEMA_VERSION {
        return (false, BTreeSet::new());
    }
    let ids = store
        .ids
        .into_iter()
        .filter(|id| is_safe_id(id))
        .take(MAX_KNOWN_IDS)
        .collect();
    (true, ids)
}

fn save_known(file: &Path, ids: &BTreeSet<String>) -> io::Result<()> {
    let payload = KnownEnabledStore {
        version: SCHEMA_VERSION,
        ids: ids.iter().cloned().collect(),
    };
    let bytes = serde_json::to_vec(&payload)
        .map_err(|e| io::Error::other(format!("序列化已知 mod 列表失败：{e}")))?;
    atomic_save(file, &bytes)
}

fn atomic_save(file: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = file.parent().unwrap_or_else(|| Path::new("."));
    let tmp: PathBuf = parent.join(format!(
        "{KNOWN_ENABLED_FILE}.tmp.{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&tmp, bytes)?;
    match fs::rename(&tmp, file) {
        Ok(()) => Ok(()),
        Err(err) => {
            #[cfg(windows)]
            {
                let _ = fs::remove_file(file);
                if fs::rename(&tmp, file).is_ok() {
                    return Ok(());
                }
            }
            let _ = fs::remove_file(&tmp);
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "whisker-mod-known-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_external_removal_once_and_skips_paused_or_forgotten() {
        let root = temp_root("lifecycle");
        // 首次缺失且无外部 mod 时静默且不创建隐藏记录。
        assert!(sync_known_enabled(&root, &[], &[]).unwrap().is_empty());
        assert!(!root.join(KNOWN_ENABLED_FILE).exists());

        fs::create_dir_all(root.join("alpha")).unwrap();
        fs::create_dir_all(root.join("beta")).unwrap();
        fs::create_dir_all(root.join("gamma")).unwrap();
        let active = vec!["alpha".into(), "beta".into(), "gamma".into()];
        assert!(sync_known_enabled(&root, &active, &[]).unwrap().is_empty());

        // alpha 被外部删除且无 .disabled；beta 被停用后删除；gamma 正常卸载前先 forget。
        fs::remove_dir_all(root.join("alpha")).unwrap();
        fs::remove_dir_all(root.join("beta")).unwrap();
        forget_known_enabled(&root, "gamma").unwrap();
        fs::remove_dir_all(root.join("gamma")).unwrap();

        let missing = sync_known_enabled(&root, &[], &["beta".into()]).unwrap();
        assert_eq!(missing, vec!["alpha".to_string()]);

        // 再次同步不再重复告警。
        assert!(
            sync_known_enabled(&root, &[], &["beta".into()])
                .unwrap()
                .is_empty()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_record_when_dir_still_exists_and_rejects_bad_id() {
        let root = temp_root("keep");
        fs::create_dir_all(root.join("broken")).unwrap();
        assert!(
            sync_known_enabled(&root, &["broken".into()], &[])
                .unwrap()
                .is_empty()
        );
        // 加载失败未出现在 loaded_external_ids，但目录仍在：不误报。
        assert!(sync_known_enabled(&root, &[], &[]).unwrap().is_empty());
        // 随后目录消失才告警。
        fs::remove_dir_all(root.join("broken")).unwrap();
        assert_eq!(
            sync_known_enabled(&root, &[], &[]).unwrap(),
            vec!["broken".to_string()]
        );
        assert!(forget_known_enabled(&root, "../escape").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
