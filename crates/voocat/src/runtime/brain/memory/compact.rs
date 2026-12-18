//! 长期记忆的评级信号词、分级压缩合并、有界提示词拼装与非核心淘汰辅助。

use std::collections::HashSet;

use super::{CORE_PREFIX, Memory, MemoryTier, PROMPT_CHAR_BUDGET, SUMMARY_PREFIX};
use crate::profile::MAX_NOTE_CHARS;

/// 压缩时优先原样保留的最近普通记录条数。
const KEEP_RECENT_ROUTINE: usize = 8;
/// 最多保留的周期摘要条数，避免摘要本身无限增长。
const MAX_SUMMARY_NOTES: usize = 3;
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

impl Memory {
    /// 按默认预算执行幂等分级压缩：核心事实 100% 保留，最老一批普通记录合并为周期摘要。
    #[cfg(test)]
    pub fn compact(&mut self) -> bool {
        self.compact_with_limits(super::COMPACT_SOFT_CAP, PROMPT_CHAR_BUDGET)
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

    pub(super) fn evict_one_non_core(&mut self) {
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

pub(super) fn has_core_signal(note: &str) -> bool {
    let lower = note.to_ascii_lowercase();
    CORE_SIGNALS
        .iter()
        .any(|sig| note.contains(sig) || lower.contains(sig))
}

pub(super) fn strip_core_prefix(note: &str) -> &str {
    note.strip_prefix(CORE_PREFIX).unwrap_or(note)
}

pub(super) fn tag_core(note: &str) -> String {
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
