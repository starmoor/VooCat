//! 长期记忆（`ID-09`）：分级权重（核心事实 / 普通记录 / 周期摘要）、自动压缩合并与向后兼容读写。

use std::{collections::HashSet, io, path::Path};

use crate::profile::{MAX_MEMORY_NOTES, MAX_NOTE_CHARS, clean_memory_note};

/// 触发自动压缩的条目数软上限。
pub const COMPACT_SOFT_CAP: usize = 24;
/// 提示词记忆块字符预算上限。
pub const PROMPT_CHAR_BUDGET: usize = 1600;
/// 压缩时优先原样保留的最近普通记录条数。
const KEEP_RECENT_ROUTINE: usize = 8;
/// 最多保留的周期摘要条数，避免摘要本身无限增长。
const MAX_SUMMARY_NOTES: usize = 3;
/// 周期摘要条目统一前缀。
pub const SUMMARY_PREFIX: &str = "早期记忆摘要：";
/// 显式/重复强化标记的核心事实前缀。
pub const CORE_PREFIX: &str = "[核心] ";
/// 摘要内单段条目最大字数，避免单条过长挤占摘要容量。
const SUMMARY_ITEM_MAX_CHARS: usize = 28;

/// 触发核心事实判定的常见中文/英文信号词（称呼、偏好、禁忌、重要日期与稳定习惯）。
const CORE_SIGNALS: &[&str] = &[
    "叫我",
    "称呼",
    "名字",
    "喜欢",
    "爱喝",
    "爱吃",
    "讨厌",
    "不喜欢",
    "过敏",
    "忌口",
    "不吃",
    "不能吃",
    "生日",
    "纪念日",
    "习惯",
    "偏好",
    "重要",
    "禁忌",
    "害怕",
    "call me",
    "allergic",
    "birthday",
];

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
    #[allow(dead_code)]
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
    #[allow(dead_code)]
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::other(format!("记忆序列化失败：{e}")))?;
        crate::settings::atomic_write(path, text.as_bytes())
    }

    /// 返回当前全部记忆条目切片。
    #[allow(dead_code)]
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
    #[allow(dead_code)]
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

    /// 按默认预算执行幂等分级压缩：核心事实 100% 保留，最老一批普通记录合并为周期摘要。
    #[allow(dead_code)]
    pub fn compact(&mut self) -> bool {
        self.compact_with_limits(COMPACT_SOFT_CAP, PROMPT_CHAR_BUDGET)
    }

    /// 按指定条数软上限与字符预算执行幂等压缩；若已在预算内且无需合并则返回 `false`。
    pub fn compact_with_limits(&mut self, soft_cap: usize, char_budget: usize) -> bool {
        let total_chars: usize = self.notes.iter().map(|n| n.chars().count()).sum();
        if self.notes.len() <= soft_cap && total_chars <= char_budget {
            return false;
        }

        let mut core = Vec::new();
        let mut routine = Vec::new();
        let mut summaries = Vec::new();
        for note in &self.notes {
            match Self::tier_of(note) {
                MemoryTier::Core => core.push(note.clone()),
                MemoryTier::Routine => routine.push(note.clone()),
                MemoryTier::Summary => summaries.push(note.clone()),
            }
        }

        let max_routine_keep = soft_cap
            .saturating_sub(core.len())
            .saturating_sub(MAX_SUMMARY_NOTES)
            .min(KEEP_RECENT_ROUTINE);
        if routine.len() <= max_routine_keep {
            return false;
        }

        let split_at = routine.len() - max_routine_keep;
        let to_merge: Vec<String> = routine.drain(..split_at).collect();
        let merged_summaries = build_summaries(&summaries, &to_merge);

        let mut next = Vec::with_capacity(core.len() + merged_summaries.len() + routine.len());
        next.extend(core);
        next.extend(merged_summaries);
        next.extend(routine);

        if next == self.notes {
            return false;
        }
        self.notes = next;
        true
    }

    /// 生成给系统提示词使用的有界记忆块：优先核心事实，其次最近普通记录，再补周期摘要。
    pub fn prompt_block(&self) -> String {
        if self.notes.is_empty() {
            return "还不了解主人，留心观察。".to_string();
        }
        let mut core = Vec::new();
        let mut routine = Vec::new();
        let mut summaries = Vec::new();
        for note in &self.notes {
            match Self::tier_of(note) {
                MemoryTier::Core => core.push(note.as_str()),
                MemoryTier::Routine => routine.push(note.as_str()),
                MemoryTier::Summary => summaries.push(note.as_str()),
            }
        }

        let mut lines = Vec::new();
        let mut used = 0usize;
        let push_line = |lines: &mut Vec<String>, used: &mut usize, note: &str, force: bool| {
            let line = format!("- {note}");
            let len = line.chars().count() + usize::from(!lines.is_empty());
            if !force && *used + len > PROMPT_CHAR_BUDGET {
                return false;
            }
            *used += len;
            lines.push(line);
            true
        };

        for note in core {
            push_line(&mut lines, &mut used, note, true);
        }
        // 最近普通记录从新到旧挑选，再恢复时间正序输出。
        let mut kept_routine = Vec::new();
        for &note in routine.iter().rev() {
            let len = note.chars().count() + 3;
            if used + len > PROMPT_CHAR_BUDGET {
                break;
            }
            used += len;
            kept_routine.push(note);
        }
        kept_routine.reverse();
        for note in kept_routine {
            lines.push(format!("- {note}"));
        }
        for note in summaries {
            if !push_line(&mut lines, &mut used, note, false) {
                break;
            }
        }
        lines.join("\n")
    }

    fn find_equivalent(&self, clean: &str) -> Option<usize> {
        let target = strip_core_prefix(clean);
        self.notes
            .iter()
            .position(|existing| strip_core_prefix(existing) == target)
    }

    fn evict_one_non_core(&mut self) {
        if let Some(pos) = self
            .notes
            .iter()
            .position(|n| Self::tier_of(n) == MemoryTier::Routine)
        {
            self.notes.remove(pos);
        } else if let Some(pos) = self
            .notes
            .iter()
            .position(|n| Self::tier_of(n) == MemoryTier::Summary)
        {
            self.notes.remove(pos);
        }
    }
}

fn has_core_signal(note: &str) -> bool {
    let lower = note.to_ascii_lowercase();
    CORE_SIGNALS
        .iter()
        .any(|sig| note.contains(sig) || lower.contains(sig))
}

fn strip_core_prefix(note: &str) -> &str {
    note.strip_prefix(CORE_PREFIX).unwrap_or(note)
}

fn tag_core(note: &str) -> String {
    if note.starts_with(CORE_PREFIX) {
        return note.to_string();
    }
    let prefix_chars = CORE_PREFIX.chars().count();
    let max_body = MAX_NOTE_CHARS.saturating_sub(prefix_chars);
    let body: String = note.chars().take(max_body).collect();
    format!("{CORE_PREFIX}{body}")
}

fn trim_summary_item(raw: &str) -> String {
    let mut s = raw.trim();
    while let Some(rest) = s.strip_prefix(SUMMARY_PREFIX) {
        s = rest.trim();
    }
    if s.chars().count() <= SUMMARY_ITEM_MAX_CHARS {
        s.to_string()
    } else {
        let head: String = s.chars().take(SUMMARY_ITEM_MAX_CHARS - 1).collect();
        format!("{head}…")
    }
}

/// 将既有摘要条目与新一批待压缩普通记录展平去重后，打包为不超过 `MAX_SUMMARY_NOTES` 条有界摘要（永不嵌套套娃）。
fn build_summaries(existing_summaries: &[String], new_routine: &[String]) -> Vec<String> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut push_item = |raw: &str| {
        let item = trim_summary_item(raw);
        if !item.is_empty() && seen.insert(item.clone()) {
            items.push(item);
        }
    };
    for sum in existing_summaries {
        let body = sum.strip_prefix(SUMMARY_PREFIX).unwrap_or(sum);
        for part in body.split('；') {
            push_item(part);
        }
    }
    for note in new_routine {
        push_item(note);
    }
    if items.is_empty() {
        return Vec::new();
    }

    let prefix_len = SUMMARY_PREFIX.chars().count();
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::from(SUMMARY_PREFIX);
    let mut cur_len = prefix_len;
    let mut has_item = false;

    for item in items {
        let item_len = item.chars().count();
        let sep_len = usize::from(has_item);
        if has_item && cur_len + sep_len + item_len > MAX_NOTE_CHARS {
            chunks.push(cur);
            cur = String::from(SUMMARY_PREFIX);
            cur_len = prefix_len;
            has_item = false;
        }
        if has_item {
            cur.push('；');
            cur_len += 1;
        }
        cur.push_str(&item);
        cur_len += item_len;
        has_item = true;
    }
    if has_item {
        chunks.push(cur);
    }
    if chunks.len() > MAX_SUMMARY_NOTES {
        chunks.drain(..chunks.len() - MAX_SUMMARY_NOTES);
    }
    chunks
}
