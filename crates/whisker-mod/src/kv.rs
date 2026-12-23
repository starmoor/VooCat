//! mod 私有持久化 KV 存储：按 `mod_id` 隔离，严守 ADR-003 容量与键值格式闸，支持原子落盘与无盘内存回退。

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use crate::manifest::{is_safe_id, read_small_text};

/// 单 mod 最多允许保存的键数量。
pub const MAX_KV_KEYS: usize = 64;
/// 单键最大字节数（仅允许 `[a-zA-Z0-9._-]`）。
pub const MAX_KV_KEY_BYTES: usize = 64;
/// 单值字符串最大字节数。
pub const MAX_KV_VALUE_BYTES: usize = 2048;
/// 单 mod 整库 JSON 上限（64 KiB）。
pub const MAX_KV_FILE_BYTES: usize = 64 * 1024;

/// 单个 mod 专属的持久化键值对存储。
#[derive(Debug, Clone)]
pub struct KvStore {
    /// 落盘路径（`<root>/.kv/<mod_id>.json`）；无盘目录或内置 mod 时为 `None`（纯内存态）。
    path: Option<PathBuf>,
    data: BTreeMap<String, String>,
}

impl KvStore {
    /// 打开指定 mod 的私有 KV；`root` 缺失、为空或不存在时自动退回内存态，不报错。
    pub fn open(root: Option<&Path>, mod_id: &str) -> Self {
        let Some(root) = root.filter(|p| !p.as_os_str().is_empty() && p.is_dir()) else {
            return Self {
                path: None,
                data: BTreeMap::new(),
            };
        };
        if !is_safe_id(mod_id) {
            return Self {
                path: None,
                data: BTreeMap::new(),
            };
        }
        let path = root.join(".kv").join(format!("{mod_id}.json"));
        let data = load_existing(&path);
        Self {
            path: Some(path),
            data,
        }
    }

    /// 构造纯内存态 KV（测试与内置只读 mod 用）。
    pub fn in_memory() -> Self {
        Self {
            path: None,
            data: BTreeMap::new(),
        }
    }

    /// 读取指定键的值。
    pub fn get(&self, key: &str) -> Result<Option<&str>, String> {
        validate_key(key)?;
        Ok(self.data.get(key).map(String::as_str))
    }

    /// 写入或覆盖键值对，并按需原子落盘。
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        validate_key(key)?;
        if value.len() > MAX_KV_VALUE_BYTES {
            return Err(format!(
                "voocat.kv.set 的 value 超过 {MAX_KV_VALUE_BYTES} 字节（当前 {} 字节）",
                value.len()
            ));
        }
        if !self.data.contains_key(key) && self.data.len() >= MAX_KV_KEYS {
            return Err(format!(
                "voocat.kv.set 超过单 mod 最多 {MAX_KV_KEYS} 个 key 的上限"
            ));
        }
        let mut next = self.data.clone();
        next.insert(key.to_string(), value.to_string());
        let encoded = encode_bounded(&next)?;
        if let Some(path) = &self.path
            && let Err(err) = atomic_write(path, &encoded)
        {
            return Err(format!("voocat.kv.set 写盘失败：{err}"));
        }
        self.data = next;
        Ok(())
    }

    /// 删除指定键；若原本存在则返回 `true`。
    pub fn delete(&mut self, key: &str) -> Result<bool, String> {
        validate_key(key)?;
        if !self.data.contains_key(key) {
            return Ok(false);
        }
        let mut next = self.data.clone();
        next.remove(key);
        let encoded = encode_bounded(&next)?;
        if let Some(path) = &self.path
            && let Err(err) = atomic_write(path, &encoded)
        {
            return Err(format!("voocat.kv.delete 写盘失败：{err}"));
        }
        self.data = next;
        Ok(true)
    }

    /// 返回按字典序排列的全部键名。
    pub fn keys(&self) -> Vec<String> {
        self.data.keys().cloned().collect()
    }
}

fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > MAX_KV_KEY_BYTES {
        return Err(format!(
            "voocat.kv 的 key 长度必须在 1..={MAX_KV_KEY_BYTES} 字节之间"
        ));
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(format!(
            "voocat.kv 的 key 仅允许字母、数字、点、下划线与连字符：{key}"
        ));
    }
    Ok(())
}

fn encode_bounded(data: &BTreeMap<String, String>) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(data).map_err(|e| format!("KV 序列化失败：{e}"))?;
    if bytes.len() > MAX_KV_FILE_BYTES {
        return Err(format!(
            "voocat.kv 整库超过 {MAX_KV_FILE_BYTES} 字节上限（当前 {} 字节）",
            bytes.len()
        ));
    }
    Ok(bytes)
}

fn load_existing(path: &Path) -> BTreeMap<String, String> {
    let Ok(text) = read_small_text(path, MAX_KV_FILE_BYTES as u64, "") else {
        return BTreeMap::new();
    };
    let Ok(raw) = serde_json::from_str::<BTreeMap<String, String>>(&text) else {
        return BTreeMap::new();
    };
    let mut clean = BTreeMap::new();
    for (k, v) in raw {
        if clean.len() >= MAX_KV_KEYS {
            break;
        }
        if validate_key(&k).is_ok() && v.len() <= MAX_KV_VALUE_BYTES {
            clean.insert(k, v);
        }
    }
    clean
}

fn reject_symlink(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("拒绝通过符号链接写入：{}", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// 原子写入：先校验 `.kv` 目录、目标与临时文件均非符号链接，再写同目录临时文件并 `rename` 覆盖。
fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        reject_symlink(parent)?;
        fs::create_dir_all(parent)?;
        reject_symlink(parent)?;
    }
    reject_symlink(path)?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    reject_symlink(&tmp)?;
    fs::write(&tmp, bytes)?;
    if let Err(err) = fs::rename(&tmp, path) {
        // Windows 上目标已存在时 rename 可能报 AlreadyExists；删除后再试一次。
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|_| {
            let _ = fs::remove_file(&tmp);
            err
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("voocat-kv-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn kv_roundtrip_atomic_persistence_and_isolation() {
        let root = temp_root("roundtrip");
        let mut a = KvStore::open(Some(&root), "mod-a");
        let mut b = KvStore::open(Some(&root), "mod-b");

        a.set("last.day", "2026-12-18").unwrap();
        a.set("count_1", "42").unwrap();
        b.set("last.day", "other").unwrap();

        assert_eq!(a.keys(), vec!["count_1", "last.day"]);
        assert_eq!(b.get("last.day").unwrap(), Some("other"));
        assert!(root.join(".kv").join("mod-a.json").is_file());

        // 重新打开能完整回读且多 mod 严格隔离。
        let mut a2 = KvStore::open(Some(&root), "mod-a");
        assert_eq!(a2.get("last.day").unwrap(), Some("2026-12-18"));
        assert_eq!(a2.get("count_1").unwrap(), Some("42"));
        assert!(a2.delete("count_1").unwrap());
        assert!(!a2.delete("count_1").unwrap());
        assert_eq!(a2.keys(), vec!["last.day"]);

        let a3 = KvStore::open(Some(&root), "mod-a");
        assert_eq!(a3.keys(), vec!["last.day"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn kv_enforces_key_format_value_size_key_cap_and_total_cap() {
        let mut kv = KvStore::in_memory();
        assert!(kv.set("", "x").unwrap_err().contains("长度"));
        assert!(kv.set("bad/key", "x").unwrap_err().contains("仅允许"));
        assert!(kv.set("a b", "x").unwrap_err().contains("仅允许"));
        assert!(
            kv.set(&"k".repeat(MAX_KV_KEY_BYTES + 1), "x")
                .unwrap_err()
                .contains("长度")
        );
        assert!(
            kv.set("ok", &"v".repeat(MAX_KV_VALUE_BYTES + 1))
                .unwrap_err()
                .contains("value")
        );

        // 达到 64 个 key 上限后拒绝第 65 个，但允许覆盖已有 key。
        for i in 0..MAX_KV_KEYS {
            kv.set(&format!("k{i:02}"), "v").unwrap();
        }
        assert!(kv.set("k64", "v").unwrap_err().contains("上限"));
        kv.set("k00", "updated").unwrap();
        assert_eq!(kv.get("k00").unwrap(), Some("updated"));

        // 整库 JSON 超过 64 KiB 时拦截（34 * 2000 > 65536）。
        let mut big = KvStore::in_memory();
        let chunk = "x".repeat(2000);
        let mut hit_cap = false;
        for i in 0..40 {
            if let Err(err) = big.set(&format!("big_{i:02}"), &chunk) {
                assert!(err.contains("整库超过"), "{err}");
                hit_cap = true;
                break;
            }
        }
        assert!(hit_cap, "应触发整库 64 KiB 上限");
    }

    #[test]
    fn kv_falls_back_to_memory_when_root_missing() {
        let missing = std::env::temp_dir().join("voocat-kv-nonexistent-dir-99999");
        let mut kv = KvStore::open(Some(&missing), "demo");
        kv.set("flag", "on").unwrap();
        assert_eq!(kv.get("flag").unwrap(), Some("on"));
        assert!(!missing.exists());
    }

    #[cfg(unix)]
    #[test]
    fn kv_refuses_symlink_kv_dir_and_target_file() {
        let root = temp_root("symlink-dir");
        let outside = temp_root("symlink-outside");
        std::os::unix::fs::symlink(&outside, root.join(".kv")).unwrap();

        let mut kv = KvStore::open(Some(&root), "mod-x");
        let err = kv.set("k", "v").unwrap_err();
        assert!(err.contains("符号链接"), "{err}");
        assert!(!outside.join("mod-x.json").exists());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}
