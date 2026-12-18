//! 长期记忆（`ID-09`）：分级权重（核心事实 / 普通记录 / 周期摘要）、自动压缩合并与向后兼容读写。
//! 子模块导航：分级信号词、压缩合并与提示词拼装 `compact`。

mod compact;

#[cfg(test)]
use std::{io, path::Path};

use self::compact::{has_core_signal, strip_core_prefix, tag_core};
use crate::profile::{MAX_MEMORY_NOTES, clean_memory_note};

/// 触发自动压缩的条目数软上限。
pub const COMPACT_SOFT_CAP: usize = 24;
/// 提示词记忆块字符预算上限。
pub const PROMPT_CHAR_BUDGET: usize = 1600;
/// 周期摘要条目统一前缀。
pub const SUMMARY_PREFIX: &str = "早期记忆摘要：";
/// 显式/重复强化标记的核心事实前缀。
pub const CORE_PREFIX: &str = "[核心] ";

/// 长期记忆条目分级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryTier {
    /// 高权重核心事实：压缩时严禁丢弃或合并丢失。
    Core,
    /// 普通日常琐碎记录：超预算时按时间先后分批压缩为摘要。
    Routine,
    /// 由早期普通记录合并生成的周期摘要条目。
    Summary,
}

/// 关于主人的长期记忆，存进实例档案（与旧版 `memory.json` 100% 兼容）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Memory {
    /// 提示词记忆块字符预算上限（供外部子模块单测引用，不改变 `brain.rs` 可见性）。
    #[cfg(test)]
    pub(crate) const PROMPT_BUDGET: usize = PROMPT_CHAR_BUDGET;
    /// 周期摘要条目统一前缀。
    #[cfg(test)]
    pub(crate) const SUMMARY_TAG: &'static str = SUMMARY_PREFIX;
    /// 核心事实条目统一前缀。
    #[cfg(test)]
    pub(crate) const CORE_TAG: &'static str = CORE_PREFIX;

    /// 从指定路径读取 `memory.json`；文件不存在返回 `Ok(None)`，兼容旧版仅含 `notes` 的 JSON。
    #[cfg(test)]
    pub fn load(path: &Path) -> io::Result<Option<Self>> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let parsed: Self = serde_json::from_str(&text).map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidData, format!("记忆读不出来：{e}"))
        })?;
        let mut mem = Self {
            notes: crate::profile::sanitize_memory(parsed.notes),
        };
        if mem.notes.len() > MAX_MEMORY_NOTES {
            mem.compact();
        }
        Ok(Some(mem))
    }

    /// 原子保存为格式化 JSON。
    #[cfg(test)]
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::other(format!("记忆序列化失败：{e}")))?;
        crate::settings::atomic_write(path, text.as_bytes())
    }

    /// 返回当前全部记忆条目切片。
    #[cfg(test)]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// 判定单条记忆的分级权重。
    pub fn tier_of(note: &str) -> MemoryTier {
        if note.starts_with(SUMMARY_PREFIX) {
            MemoryTier::Summary
        } else if note.starts_with(CORE_PREFIX) || has_core_signal(note) {
            MemoryTier::Core
        } else {
            MemoryTier::Routine
        }
    }

    /// 记下一条关于主人的事：自动去重、重复提及强化为核心事实，超上限时保护核心事实并压缩旧记录。
    pub fn remember(&mut self, note: &str) {
        let Some(clean) = clean_memory_note(note) else {
            return;
        };
        if let Some(pos) = self.find_equivalent(&clean) {
            // 再次提及的普通条目升级为核心事实，防止后续被压缩挤掉。
            if Self::tier_of(&self.notes[pos]) == MemoryTier::Routine {
                let promoted = tag_core(&clean);
                self.notes[pos] = promoted;
            }
            return;
        }
        if self.notes.len() >= MAX_MEMORY_NOTES {
            let has_protected = self
                .notes
                .iter()
                .any(|n| Self::tier_of(n) != MemoryTier::Routine);
            if has_protected {
                self.compact_with_limits(
                    COMPACT_SOFT_CAP.min(MAX_MEMORY_NOTES - 1),
                    PROMPT_CHAR_BUDGET,
                );
                if self.notes.len() >= MAX_MEMORY_NOTES {
                    self.evict_one_non_core();
                }
            } else {
                self.notes.remove(0);
            }
        }
        if self.notes.len() < MAX_MEMORY_NOTES {
            self.notes.push(clean);
        }
    }

    /// 显式以高权重核心事实记下一条记忆（压缩时永不丢弃或合并）。
    pub fn remember_core(&mut self, note: &str) {
        let Some(clean) = clean_memory_note(note) else {
            return;
        };
        let core = if Self::tier_of(&clean) == MemoryTier::Core {
            clean
        } else {
            tag_core(&clean)
        };
        if let Some(pos) = self.find_equivalent(strip_core_prefix(&core)) {
            self.notes[pos] = core;
            return;
        }
        if self.notes.len() >= MAX_MEMORY_NOTES {
            self.compact_with_limits(
                COMPACT_SOFT_CAP.min(MAX_MEMORY_NOTES - 1),
                PROMPT_CHAR_BUDGET,
            );
            if self.notes.len() >= MAX_MEMORY_NOTES {
                self.evict_one_non_core();
            }
        }
        if self.notes.len() < MAX_MEMORY_NOTES {
            self.notes.push(core);
        }
    }

    /// 删掉所有含该词组的记忆（核心、普通与摘要条目均可精准删除）。返回删没删到。
    pub fn forget(&mut self, needle: &str) -> bool {
        if needle.is_empty() {
            return false;
        }
        let before = self.notes.len();
        self.notes.retain(|n| !n.contains(needle));
        self.notes.len() != before
    }

    fn find_equivalent(&self, clean: &str) -> Option<usize> {
        let target = strip_core_prefix(clean);
        self.notes
            .iter()
            .position(|existing| strip_core_prefix(existing) == target)
    }
}
