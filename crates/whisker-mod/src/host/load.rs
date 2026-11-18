//! 装 mod：从 mods 目录与编进程序的内置清单读清单、可选 `pools.toml` 与入口脚本，经拓扑与优先级编排后装载。`voocat mod check` 也在这里。
//! 装进来的 mod 与盘上的、内置的走同一条路，沙箱一样严。

use std::collections::HashMap;

use super::*;

/// 入口脚本的大小上限。
const MAX_ENTRY_BYTES: u64 = 256 * 1024;
/// 一个实例最多装几个 mod。每个 mod 一个 Lua 状态，各自登记多少另有上限，乘起来才是主循环一拍要跑的量。
/// 按目录名排序取前几个，装哪些不随读盘顺序变。
pub const MAX_MODS: usize = 32;

/// 编进可执行文件里的 mod，跟着程序一起发，比如猫的默认台词。
/// 用户可以用同 id 的目录盖掉它，也可以用 `<id>.disabled` 记号停掉它。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundledMod {
    pub id: &'static str,
    /// `mod.toml` 的内容。
    pub manifest: &'static str,
    /// 入口脚本的内容。
    pub entry: &'static str,
}

/// 停用一个 mod 的记号：mods 目录里一个叫 `<id>.disabled` 的文件，内容无所谓。
/// 装在盘上的与内置的都认它。做成文件而不是一张配置表，是为了不用再管两个进程同时改那张表。
pub const DISABLED_SUFFIX: &str = ".disabled";

struct PreparedSource {
    source: Source,
    manifest: Manifest,
    discovery_index: usize,
}

impl ModHost {
    /// 从 `root` 下的每个子目录装一个 mod，不装内置的。目录名必须等于清单里的 id。
    /// 返回宿主与每个 mod 的装载报告，报告只用来记日志，装不上几个都不算失败。
    pub fn load(root: impl Into<PathBuf>, host: Rc<HostFns>) -> (ModHost, Vec<ModReport>) {
        ModHost::load_with(root, host, &[])
    }

    /// 从 `root` 下的每个子目录装一个 mod，再装上 `bundled` 里编进程序的那几份。
    /// 盘上有与内置同 id 的目录时，用盘上的那份，用户改过的压过随程序发的。
    pub fn load_with(
        root: impl Into<PathBuf>,
        host: Rc<HostFns>,
        bundled: &[BundledMod],
    ) -> (ModHost, Vec<ModReport>) {
        let mut me = ModHost {
            root: root.into(),
            host,
            bundled: bundled.to_vec(),
            paused: Vec::new(),
            mods: Vec::new(),
            pools: MergedPools::new(),
            pool_draw_seq: 0,
            unsaid: Vec::new(),
        };
        let reports = me.load_all();
        (me, reports)
    }

    /// 停用或恢复一个 mod。停用就是放一个记号文件，恢复是把它拿走。运行中的实例要重载才生效。
    /// id 会拼进文件名，不合规的报用法错误，不让它爬出 mods 目录。
    pub fn set_disabled(mods_root: &Path, id: &str, disabled: bool) -> io::Result<()> {
        if !crate::manifest::is_safe_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("mod 的 id 不合规：{id}"),
            ));
        }
        let marker = mods_root.join(format!("{id}{DISABLED_SUFFIX}"));
        if disabled {
            std::fs::create_dir_all(mods_root)?;
            std::fs::File::create(&marker)?;
        } else {
            match std::fs::remove_file(&marker) {
                Ok(()) => {}
                // 本来就没停用，不用报错。
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// 只装 `dir` 这一个 mod，看它登记了什么。给 `voocat mod check` 用：作者写完一个 mod，
    /// 不用起实例就能知道装不装得上、工具与钩子的描述对不对。
    pub fn check(dir: &Path) -> Result<Json, String> {
        let Some(parent) = dir.parent() else {
            return Err(format!("{} 没有上级目录", dir.display()));
        };
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        let wanted = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let real = real_entry(parent, &wanted)?;
        let mut me = ModHost {
            root: parent.to_path_buf(),
            host: Rc::new(HostFns {
                state: Rc::new(|| json!({})),
                now_ms: Rc::new(|| 0),
            }),
            bundled: Vec::new(),
            paused: Vec::new(),
            mods: Vec::new(),
            pools: MergedPools::new(),
            pool_draw_seq: 0,
            unsaid: Vec::new(),
        };
        me.load_one(&real)?;
        let module = &me.mods[0];
        let registration = module.registration.borrow();
        Ok(json!({
            "id": module.manifest.id,
            "name": module.manifest.name,
            "version": module.manifest.version,
            "api_version": module.manifest.api_version,
            "priority": module.manifest.priority,
            "capabilities": module.manifest.capabilities,
            "permissions": module.manifest.permissions,
            "budget": module.manifest.budget.clamped(),
            "pools": me.pools.reason_count(),
            "tools": registration
                .tools
                .iter()
                .map(|(spec, _)| json!({
                    "name": format!("{}{NAME_SEPARATOR}{}", module.manifest.id, spec.name),
                    "description": spec.description,
                    "parameters": spec.parameters,
                }))
                .collect::<Vec<Json>>(),
            "hooks": {
                "speech": registration.on_speech.len(),
                "signal": registration.on_signal.len(),
            },
            "timers": registration.timers.iter().map(|t| t.minutes).collect::<Vec<u64>>(),
            "persona": registration.persona,
            // 原样交出去：颜色对不对只有 `whisker-render` 认得，`voocat mod check` 拿它去验。
            "look": registration.look,
        }))
    }

    /// 重新读盘。重载后各 mod 的定时器从头计时，连续出错计数清零。
    pub fn reload(&mut self) -> Vec<ModReport> {
        self.load_all()
    }

    fn load_all(&mut self) -> Vec<ModReport> {
        self.mods.clear();
        self.paused.clear();
        self.pools.clear();
        self.pool_draw_seq = 0;
        let mut reports = Vec::new();
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => Some(entries),
            // 没有 mods 目录是常态：盘上一个都没有，内置的照装。
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                reports.push(ModReport {
                    id: self.root.display().to_string(),
                    ok: false,
                    message: format!("mods 目录读不出来：{e}"),
                });
                return reports;
            }
        };
        let mut dirs: Vec<PathBuf> = Vec::new();
        let mut unreadable: Option<io::Error> = None;
        if let Some(entries) = entries {
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) => {
                        unreadable.get_or_insert(e);
                        continue;
                    }
                };
                let path = entry.path();
                let name = file_name(&path);
                if name.starts_with('.') || name == "__MACOSX" {
                    continue;
                }
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.file_type().is_dir() {
                    dirs.push(path);
                } else if let Some(id) = name.strip_suffix(DISABLED_SUFFIX) {
                    self.paused.push(id.to_string());
                }
            }
        }
        if let Some(e) = unreadable {
            reports.push(ModReport {
                id: self.root.display().to_string(),
                ok: false,
                message: format!("mods 目录里有条目读不出来：{e}"),
            });
        }
        dirs.sort();
        self.paused.sort();
        let paused = |id: &str| self.paused.iter().any(|paused| paused == id);
        let disk_cap = MAX_MODS.saturating_sub(self.bundled.len());
        let mut sources: Vec<Source> = Vec::new();
        for dir in dirs {
            let name = file_name(&dir);
            if paused(&name) {
                continue;
            }
            if sources.len() >= disk_cap {
                reports.push(ModReport {
                    id: name,
                    ok: false,
                    message: format!(
                        "mod 太多了，一个实例最多装 {MAX_MODS} 个，按目录名排序取前 {disk_cap} 个"
                    ),
                });
                continue;
            }
            sources.push(Source::Disk(dir));
        }
        for bundled in &self.bundled {
            if sources
                .iter()
                .any(|source| matches!(source, Source::Disk(dir) if file_name(dir) == bundled.id))
            {
                continue;
            }
            if paused(bundled.id) {
                continue;
            }
            sources.push(Source::Bundled(*bundled));
        }

        // 先解析清单再做拓扑 + 优先级编排；清单不合法的直接记录失败报告，不阻塞其余 mod。
        let mut prepared_by_id: HashMap<String, PreparedSource> = HashMap::new();
        let mut candidates: Vec<OrderCandidate> = Vec::new();
        for (discovery_index, source) in sources.into_iter().enumerate() {
            let fallback_name = source_name(&source);
            match prepare_source(source, discovery_index) {
                Ok(prep) => {
                    if prepared_by_id.contains_key(&prep.manifest.id) {
                        reports.push(ModReport {
                            id: prep.manifest.id,
                            ok: false,
                            message: "同一个 id 装了两遍".into(),
                        });
                        continue;
                    }
                    candidates.push(OrderCandidate {
                        id: prep.manifest.id.clone(),
                        priority: prep.manifest.priority,
                        load_after: prep.manifest.load_after.clone(),
                        conflicts: prep.manifest.conflicts.clone(),
                        bundled: matches!(prep.source, Source::Bundled(_)),
                        discovery_index: prep.discovery_index,
                    });
                    prepared_by_id.insert(prep.manifest.id.clone(), prep);
                }
                Err(message) => reports.push(ModReport {
                    id: fallback_name,
                    ok: false,
                    message,
                }),
            }
        }

        let plan = resolve_load_order(&candidates);
        for skipped in plan.skipped {
            reports.push(ModReport {
                id: skipped.id,
                ok: false,
                message: skipped.message,
            });
        }
        for warning in plan.warnings {
            self.record_failure(ModError::config(format!(
                "{}：{}",
                warning.id, warning.message
            )));
        }

        for id in plan.ordered {
            let Some(prep) = prepared_by_id.remove(&id) else {
                continue;
            };
            match self.load_prepared(prep) {
                Ok(loaded_id) => reports.push(ModReport {
                    id: loaded_id,
                    ok: true,
                    message: String::new(),
                }),
                Err(message) => reports.push(ModReport {
                    id,
                    ok: false,
                    message,
                }),
            }
        }
        reports
    }

    /// 装盘上的一个 mod。`voocat mod check` 与装载都走它。
    fn load_one(&mut self, dir: &Path) -> Result<String, String> {
        let prep = prepare_source(Source::Disk(dir.to_path_buf()), 0)?;
        self.load_prepared(prep)
    }

    /// 装一个已解析清单的 mod。盘上的从目录读可选 `pools.toml`、`sprites.toml` 与入口脚本；内置的从内存读。
    fn load_prepared(&mut self, prep: PreparedSource) -> Result<String, String> {
        let manifest = prep.manifest;
        let (entry, entry_name, asset_dir, mod_pools, mod_sprites) = match &prep.source {
            Source::Bundled(bundled) => (
                bundled.entry.to_string(),
                manifest.entry.clone(),
                None,
                None,
                None,
            ),
            Source::Disk(dir) => {
                let mod_pools = ModPools::load_optional(dir)?;
                let mod_sprites = crate::sprites::SpritePackSpec::load_optional(dir)?;
                let entry_path = dir.join(&manifest.entry);
                let entry = if (mod_pools.is_some() || mod_sprites.is_some())
                    && manifest.entry == "init.lua"
                    && std::fs::symlink_metadata(&entry_path).is_err()
                {
                    // 零 Lua 声明式内容包 mod：提供了 pools.toml 或 sprites.toml 且未写 init.lua 时直接空脚本通过。
                    String::new()
                } else {
                    crate::manifest::read_small_text(&entry_path, MAX_ENTRY_BYTES, "")?
                };
                (
                    entry,
                    manifest.entry.clone(),
                    Some(dir.clone()),
                    mod_pools,
                    mod_sprites,
                )
            }
        };
        if self.mods.iter().any(|m| m.manifest.id == manifest.id) {
            return Err("同一个 id 装了两遍".into());
        }
        let sandbox =
            Sandbox::new(manifest.budget.clamped()).map_err(|e| format!("Lua 沙箱起不来：{e}"))?;
        let read_asset: AssetReader = match &asset_dir {
            Some(dir) => {
                let asset_dir = dir.clone();
                Rc::new(move |name| crate::assets::read(&asset_dir, name))
            }
            None => Rc::new(|_| {
                Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "内置 mod 没有素材目录",
                ))
            }),
        };
        let kv = if matches!(prep.source, Source::Bundled(_)) {
            crate::kv::KvStore::in_memory()
        } else {
            crate::kv::KvStore::open(Some(&self.root), &manifest.id)
        };
        let state = install(
            sandbox.lua(),
            manifest.permissions.clone(),
            Rc::clone(&self.host),
            read_asset,
            Rc::new(RefCell::new(kv)),
        )
        .map_err(|e| format!("宿主接口装不上：{e}"))?;
        if !entry.is_empty() {
            sandbox.arm();
            sandbox
                .lua()
                .load(&entry)
                .set_name(entry_name.clone())
                .set_mode(mlua::chunk::ChunkMode::Text)
                .exec()
                .map_err(|e| format!("{entry_name} 跑不起来：{}", describe(&e)))?;
        }
        *state.session.borrow_mut() = Session {
            registering: false,
            intents: Vec::new(),
        };
        let id = manifest.id.clone();
        if let Some(pools) = &mod_pools {
            self.pools.merge_mod(&id, pools);
        }
        self.mods.push(Mod {
            manifest,
            bundled: matches!(prep.source, Source::Bundled(_)),
            dir: asset_dir,
            sprites: mod_sprites,
            sandbox,
            session: state.session,
            registration: state.registration,
            failures: 0,
            disabled: None,
        });
        Ok(id)
    }

    /// 被记号文件停掉的 id，排过序。
    pub fn paused(&self) -> &[String] {
        &self.paused
    }

    /// 编进程序的 mod 有哪几个 id。
    pub fn bundled_ids(&self) -> Vec<&'static str> {
        self.bundled.iter().map(|bundled| bundled.id).collect()
    }
}

fn prepare_source(source: Source, discovery_index: usize) -> Result<PreparedSource, String> {
    let manifest = match &source {
        Source::Bundled(bundled) => {
            let manifest = crate::Manifest::parse(bundled.manifest).map_err(|e| e.to_string())?;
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

/// 一个 mod 的来处：盘上的目录，或者编进程序的文本。
#[derive(Debug, Clone)]
enum Source {
    Disk(PathBuf),
    Bundled(BundledMod),
}

fn source_name(source: &Source) -> String {
    match source {
        Source::Disk(dir) => file_name(dir),
        Source::Bundled(bundled) => bundled.id.to_string(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// `parent` 下叫 `wanted` 的目录，交回磁盘上真实写法的路径。先原样比，比不上再不分大小写比。
fn real_entry(parent: &Path, wanted: &str) -> Result<PathBuf, String> {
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

        use std::rc::Rc;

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
