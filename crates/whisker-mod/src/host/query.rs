//! 宿主只读查询、外观与序列帧资产汇总及状态摘要构建。

use std::path::Path;

use serde_json::{Value as Json, json};

use super::{MergedPools, ModHost};
use crate::{
    api::PersonaExtra,
    error::ModError,
    tool::{NAME_SEPARATOR, Tool},
};

impl ModHost {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 只读查看当前合并后的声明式台词/反馈池。
    pub fn pools(&self) -> &MergedPools {
        &self.pools
    }

    /// 有没有装着这个 id 的 mod。停用的也算：它的工具调不到，报错要说是它停了，不是不认识。
    pub fn owns(&self, mod_id: &str) -> bool {
        self.mods.iter().any(|m| m.manifest.id == mod_id)
    }

    /// 这个带前缀的名字是不是哪个装着的 mod 登记过的工具。停用的 mod 也算：调它的工具时报“已停用”，不报“不认识”。
    pub fn owns_tool(&self, full_name: &str) -> bool {
        let Some((mod_id, name)) = full_name.split_once(NAME_SEPARATOR) else {
            return false;
        };
        self.mods.iter().any(|m| {
            m.manifest.id == mod_id
                && m.registration
                    .borrow()
                    .tools
                    .iter()
                    .any(|(spec, _)| spec.name == name)
        })
    }

    /// 装了几个还在干活的 mod。
    pub fn active_count(&self) -> usize {
        self.mods.iter().filter(|m| m.disabled.is_none()).count()
    }

    /// 还在干活的 mod 的下标。停用的与没有的都不算。
    pub(super) fn active_index(&self, mod_id: &str) -> Option<usize> {
        self.mods
            .iter()
            .position(|m| m.manifest.id == mod_id && m.disabled.is_none())
    }

    /// 所有活跃 mod 登记的工具，名字带 mod 前缀。
    pub fn tools(&self) -> Vec<Tool> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .flat_map(|m| {
                let registration = m.registration.borrow();
                registration
                    .tools
                    .iter()
                    .map(|(spec, _)| Tool {
                        mod_id: m.manifest.id.clone(),
                        spec: spec.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// 各 mod 往系统提示词里加的话，按装载顺序。
    pub fn persona_extras(&self) -> Vec<PersonaExtra> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .flat_map(|m| m.registration.borrow().persona.clone())
            .collect()
    }

    /// 各 mod 的形象配色覆盖。返回 mod id 与它的 `look` 表。
    pub fn look_overrides(&self) -> Vec<(String, Json)> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .filter_map(|m| {
                let look = m.registration.borrow().look.clone();
                look.map(|look| (m.manifest.id.clone(), look))
            })
            .collect()
    }

    /// 各活跃 mod 声明的序列帧清单 `sprites.toml`，严格按 `ModHost` 编排后的加载顺序返回。
    pub fn sprite_packs(&self) -> Vec<(String, &crate::sprites::SpritePackSpec)> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .filter_map(|m| m.sprites.as_ref().map(|spec| (m.manifest.id.clone(), spec)))
            .collect()
    }

    /// 按 mod id 与相对路径安全读取该 mod 目录下的序列帧 PNG 资产（拒绝穿越、符号链接、超 512 KiB 与非 PNG 魔数）。
    pub fn read_sprite_png(&self, mod_id: &str, rel_path: &str) -> Result<Vec<u8>, ModError> {
        let index = match self.active_index(mod_id) {
            Some(index) => index,
            None => {
                return match self.mods.iter().find(|m| m.manifest.id == mod_id) {
                    Some(module) => Err(ModError::disabled(
                        mod_id,
                        module.disabled.clone().unwrap_or_default(),
                    )),
                    None => Err(ModError::unknown(mod_id, "这个 mod")),
                };
            }
        };
        let dir = self.mods[index]
            .dir
            .as_deref()
            .ok_or_else(|| ModError::config(format!("内置 mod {mod_id} 没有盘上序列帧资产目录")))?;
        crate::sprites::read_sprite_png(dir, rel_path)
    }

    /// 给状态与 `voocat mod list` 看的清单。
    pub fn summary(&self) -> Json {
        let mods: Vec<Json> = self
            .mods
            .iter()
            .map(|m| {
                let registration = m.registration.borrow();
                json!({
                    "id": m.manifest.id,
                    "name": m.manifest.name,
                    "version": m.manifest.version,
                    "api_version": m.manifest.api_version,
                    "priority": m.manifest.priority,
                    "capabilities": m.manifest.capabilities,
                    "permissions": m.manifest.permissions,
                    "tools": registration.tools.len(),
                    "hooks": registration.on_speech.len() + registration.on_signal.len(),
                    "timers": registration.timers.len(),
                    "bundled": m.bundled,
                    "failures": m.failures,
                    "disabled": m.disabled,
                })
            })
            .collect();
        json!({
            "root": self.root,
            "mods": mods,
            "paused": self.paused,
            "bundled": self.bundled_ids(),
        })
    }
}
