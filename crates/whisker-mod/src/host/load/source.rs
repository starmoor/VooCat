//! Mod 来源发现与清单预检：区分盘上目录与内置文本、大小写回退路径解析及符号链接隔离测试。

use std::path::{Path, PathBuf};

use crate::Manifest;

use super::BundledMod;

pub(super) struct PreparedSource {
    pub(super) source: Source,
    pub(super) manifest: Manifest,
    pub(super) discovery_index: usize,
}

/// 一个 mod 的来处：盘上的目录，或者编进程序的文本。
#[derive(Debug, Clone)]
pub(super) enum Source {
    Disk(PathBuf),
    Bundled(BundledMod),
}

pub(super) fn prepare_source(
    source: Source,
    discovery_index: usize,
) -> Result<PreparedSource, String> {
    let manifest = match &source {
        Source::Bundled(bundled) => {
            let manifest = Manifest::parse(bundled.manifest).map_err(|e| e.to_string())?;
            if manifest.id != bundled.id {
                return Err(format!(
                    "内置 mod 的 id 对不上：{} 写的是 {}",
                    bundled.id, manifest.id
                ));
            }
            if manifest.entry != "init.lua" {
                return Err("内置 mod 的入口只能是 init.lua".to_string());
            }
            manifest
        }
        Source::Disk(dir) => {
            if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_dir()) {
                return Err(format!("{} 不是真实的 mod 目录", dir.display()));
            }
            let manifest = crate::manifest::load(dir).map_err(|e| e.to_string())?;
            let dir_name = file_name(dir);
            if dir_name != manifest.id {
                return Err(format!(
                    "目录名 {dir_name} 与清单里的 id {} 不一致",
                    manifest.id
                ));
            }
            manifest
        }
    };
    Ok(PreparedSource {
        source,
        manifest,
        discovery_index,
    })
}

pub(super) fn source_name(source: &Source) -> String {
    match source {
        Source::Disk(dir) => file_name(dir),
        Source::Bundled(bundled) => bundled.id.to_string(),
    }
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// `parent` 下叫 `wanted` 的目录，交回磁盘上真实写法的路径。先原样比，比不上再不分大小写比。
pub(super) fn real_entry(parent: &Path, wanted: &str) -> Result<PathBuf, String> {
    let entries =
        std::fs::read_dir(parent).map_err(|e| format!("{} 读不出来：{e}", parent.display()))?;
    let mut folded = None;
    let mut unreadable = None;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                unreadable.get_or_insert(e);
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if name == wanted {
            return Ok(entry.path());
        }
        if name.eq_ignore_ascii_case(wanted) && folded.is_none() {
            folded = Some(entry.path());
        }
    }
    match (folded, unreadable) {
        (Some(path), _) => Ok(path),
        (None, Some(e)) => Err(format!(
            "{} 里有条目读不出来，找不到也可能是这个原因：{e}",
            parent.display()
        )),
        (None, None) => Err(format!("{} 里没有 {}", parent.display(), wanted)),
    }
}

#[cfg(all(test, unix))]
mod symlink_tests {
    use std::path::PathBuf;
    use std::rc::Rc;

    use crate::{HostFns, ModHost};

    fn tmp_root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("whisker-mod-sym-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn load_all_and_check_reject_top_level_symlink_dir() {
        let base = tmp_root("top");
        let mods = base.join("mods");
        let outside = base.join("outside");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(
            outside.join("mod.toml"),
            "id = \"sym\"\nname = \"sym\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(outside.join("init.lua"), "").unwrap();
        let link = mods.join("sym");
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        let (host, reports) = ModHost::load(
            mods,
            Rc::new(HostFns {
                state: Rc::new(|| serde_json::json!({})),
                now_ms: Rc::new(|| 0),
            }),
        );
        assert!(reports.is_empty(), "应忽略顶层符号链接：{reports:?}");
        assert_eq!(host.active_count(), 0);

        let err = ModHost::check(&link).unwrap_err();
        assert!(err.contains("不是真实的 mod 目录"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
