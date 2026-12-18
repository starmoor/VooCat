//! 单个 mod 沙箱实例化、`pools.toml`/`sprites.toml` 加载与 `voocat mod check` 离线检验。

use super::source::{PreparedSource, Source, prepare_source, real_entry};
use super::*;

/// 入口脚本的大小上限。
const MAX_ENTRY_BYTES: u64 = 256 * 1024;

impl ModHost {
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
        let sprites: Vec<Json> = module
            .sprites
            .as_ref()
            .map(|spec| {
                spec.strips
                    .iter()
                    .map(|(key, strip)| {
                        json!({
                            "key": key,
                            "file": strip.file,
                            "frames": strip.frames,
                            "fps": strip.fps,
                            "anchor_x": strip.anchor_x,
                            "anchor_y": strip.anchor_y,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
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
            "sprites": sprites,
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

    /// 只读装盘上的一个 mod（供 `voocat mod check` 使用，KV 仅走内存避免污染上级目录）。
    fn load_one(&mut self, dir: &Path) -> Result<String, String> {
        let prep = prepare_source(Source::Disk(dir.to_path_buf()), 0)?;
        self.load_prepared(prep, false)
    }

    /// 装一个已解析清单的 mod。盘上的从目录读可选 `pools.toml`、`sprites.toml` 与入口脚本；内置的从内存读。
    pub(super) fn load_prepared(
        &mut self,
        prep: PreparedSource,
        persist_kv: bool,
    ) -> Result<String, String> {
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
        let kv = if !persist_kv || matches!(prep.source, Source::Bundled(_)) {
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
}
