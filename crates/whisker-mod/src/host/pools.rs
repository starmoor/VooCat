//! 声明式台词/反馈池：从 mod 根目录读取可选 `pools.toml`（零 Lua 即可扩展内容），按加载顺序叠加/替换并支持权重与防连续重复抽样。

use std::{collections::BTreeMap, path::Path};

use serde::Deserialize;

/// `pools.toml` 文件大小上限（ADR-003 边界保护）。
pub const MAX_POOLS_BYTES: u64 = 128 * 1024;
/// 单个 mod 最多声明的原因键数量。
pub const MAX_REASONS_PER_MOD: usize = 64;
/// 单个原因键最多声明的台词条数。
pub const MAX_LINES_PER_REASON: usize = 256;
/// 单条台词最大字数。
const MAX_LINE_CHARS: usize = 200;
/// 权重允许区间。
const MIN_WEIGHT: u16 = 1;
const MAX_WEIGHT: u16 = 100;

/// 某原因键在多 mod 合并时的叠加策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PoolMode {
    /// 默认向合并池追加条目。
    #[default]
    Append,
    /// 清空此前先载入的条目并替换为当前 mod 的条目。
    Replace,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum RawPoolLine {
    Simple(String),
    Weighted {
        text: String,
        #[serde(default = "default_weight")]
        weight: u16,
    },
}

fn default_weight() -> u16 {
    1
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReasonPool {
    #[serde(default)]
    mode: PoolMode,
    #[serde(default)]
    lines: Vec<RawPoolLine>,
}

/// 单个 mod 解析校验后的声明式内容池。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModPools {
    pub reasons: BTreeMap<String, ReasonPool>,
}

/// 单个原因键对应的模式与台词条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasonPool {
    pub mode: PoolMode,
    pub lines: Vec<PoolLine>,
}

/// 单条声明式台词及其抽样权重。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolLine {
    pub text: String,
    pub weight: u16,
}

/// 合并池中的单条台词记录（附带来源 mod id）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolEntry {
    pub mod_id: String,
    pub text: String,
    pub weight: u16,
}

impl ModPools {
    /// 解析并校验 `pools.toml` 文本。
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: BTreeMap<String, RawReasonPool> =
            toml::from_str(text).map_err(|e| format!("pools.toml 读不出来：{e}"))?;
        if raw.len() > MAX_REASONS_PER_MOD {
            return Err(format!(
                "pools.toml 里的原因键太多（{} > {MAX_REASONS_PER_MOD}）",
                raw.len()
            ));
        }
        let mut reasons = BTreeMap::new();
        for (reason, section) in raw {
            if !is_valid_reason(&reason) {
                return Err(format!("pools.toml 的原因键不合规：{reason}"));
            }
            if section.lines.len() > MAX_LINES_PER_REASON {
                return Err(format!(
                    "pools.toml 中 {reason} 的条数过多（{} > {MAX_LINES_PER_REASON}）",
                    section.lines.len()
                ));
            }
            let mut lines = Vec::with_capacity(section.lines.len());
            for item in section.lines {
                let (raw_text, weight) = match item {
                    RawPoolLine::Simple(t) => (t, 1),
                    RawPoolLine::Weighted { text, weight } => (text, weight),
                };
                let trimmed = raw_text.trim();
                if trimmed.is_empty() || trimmed.chars().count() > MAX_LINE_CHARS {
                    return Err(format!(
                        "pools.toml 中 {reason} 存在空台词或超过 {MAX_LINE_CHARS} 字的条目"
                    ));
                }
                if !(MIN_WEIGHT..=MAX_WEIGHT).contains(&weight) {
                    return Err(format!(
                        "pools.toml 中 {reason} 的 weight 超出 {MIN_WEIGHT}..={MAX_WEIGHT}：{weight}"
                    ));
                }
                lines.push(PoolLine {
                    text: trimmed.to_string(),
                    weight,
                });
            }
            if !lines.is_empty() {
                reasons.insert(
                    reason,
                    ReasonPool {
                        mode: section.mode,
                        lines,
                    },
                );
            }
        }
        Ok(Self { reasons })
    }

    /// 从 mod 目录读取可选的 `pools.toml`：不存在返回 `Ok(None)`，超限/符号链接/格式错返回 `Err`。
    pub fn load_optional(dir: &Path) -> Result<Option<Self>, String> {
        let path = dir.join("pools.toml");
        if std::fs::symlink_metadata(&path).is_err() {
            return Ok(None);
        }
        let text = crate::manifest::read_small_text(&path, MAX_POOLS_BYTES, "")?;
        Self::parse(&text).map(Some)
    }
}

fn is_valid_reason(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 48
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// 多 mod 合并后的只读台词/反馈池，支持确定性权重抽样与防连续重复。
#[derive(Debug, Clone, Default)]
pub struct MergedPools {
    pools: BTreeMap<String, Vec<PoolEntry>>,
    last_picked: BTreeMap<String, usize>,
}

impl MergedPools {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.pools.clear();
        self.last_picked.clear();
    }

    /// 按加载顺序合入单个 mod 的声明式内容池。
    pub fn merge_mod(&mut self, mod_id: &str, mod_pools: &ModPools) {
        for (reason, section) in &mod_pools.reasons {
            let entries = self.pools.entry(reason.clone()).or_default();
            if section.mode == PoolMode::Replace {
                entries.clear();
                self.last_picked.remove(reason);
            }
            for line in &section.lines {
                entries.push(PoolEntry {
                    mod_id: mod_id.to_string(),
                    text: line.text.clone(),
                    weight: line.weight,
                });
            }
        }
    }

    pub fn entries(&self, reason: &str) -> &[PoolEntry] {
        self.pools.get(reason).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn reason_count(&self) -> usize {
        self.pools.len()
    }

    /// 按权重确定性抽样一条台词，当候选 `>= 2` 条时跳过上一条以避免连续重复。
    pub fn sample(&mut self, reason: &str, seed: u64) -> Option<&PoolEntry> {
        let entries = self.pools.get(reason)?;
        if entries.is_empty() {
            return None;
        }
        if entries.len() == 1 {
            self.last_picked.insert(reason.to_string(), 0);
            return Some(&entries[0]);
        }

        let prev = self.last_picked.get(reason).copied();
        let total_weight: u64 = entries
            .iter()
            .enumerate()
            .filter(|&(idx, _)| prev != Some(idx))
            .map(|(_, e)| u64::from(e.weight))
            .sum();
        if total_weight == 0 {
            return None;
        }

        let target = mix_seed(seed, reason, prev.unwrap_or(usize::MAX)) % total_weight;
        let mut acc = 0u64;
        let mut chosen = 0usize;
        for (idx, entry) in entries.iter().enumerate() {
            if prev == Some(idx) {
                continue;
            }
            acc += u64::from(entry.weight);
            if target < acc {
                chosen = idx;
                break;
            }
        }
        self.last_picked.insert(reason.to_string(), chosen);
        entries.get(chosen)
    }
}

fn mix_seed(seed: u64, reason: &str, prev: usize) -> u64 {
    let mut h = seed ^ (prev as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for &b in reason.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x1000_0000_01B3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_and_replace_merge_correctly() {
        let p1 = ModPools::parse(
            r#"
            [petted]
            lines = ["呼噜呼噜", { text = "挠耳根", weight = 5 }]
            [morning]
            lines = ["早安"]
            "#,
        )
        .unwrap();
        let p2 = ModPools::parse(
            r#"
            [petted]
            mode = "append"
            lines = ["再摸两下"]
            [morning]
            mode = "replace"
            lines = ["起床干活啦"]
            "#,
        )
        .unwrap();

        let mut merged = MergedPools::new();
        merged.merge_mod("base", &p1);
        merged.merge_mod("addon", &p2);

        let petted: Vec<&str> = merged
            .entries("petted")
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(petted, vec!["呼噜呼噜", "挠耳根", "再摸两下"]);

        let morning: Vec<&str> = merged
            .entries("morning")
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(morning, vec!["起床干活啦"]);
        assert_eq!(merged.entries("morning")[0].mod_id, "addon");
    }

    #[test]
    fn weighted_sampling_and_no_consecutive_repeat() {
        let pools = ModPools::parse(
            r#"
            [idle]
            lines = [
                { text = "轻条目", weight = 1 },
                { text = "重条目", weight = 50 },
                { text = "中条目", weight = 10 },
            ]
            "#,
        )
        .unwrap();
        let mut merged = MergedPools::new();
        merged.merge_mod("test", &pools);

        let mut prev = String::new();
        let mut heavy_hits = 0usize;
        let mut light_hits = 0usize;
        for step in 0..120u64 {
            let picked = merged.sample("idle", step).unwrap().text.clone();
            assert_ne!(picked, prev, "第 {step} 次抽样不应连续重复");
            if picked == "重条目" {
                heavy_hits += 1;
            } else if picked == "轻条目" {
                light_hits += 1;
            }
            prev = picked;
        }
        assert!(heavy_hits > light_hits, "高权重应明显多于低权重");
    }

    #[test]
    fn oversized_pools_file_and_invalid_weights_are_rejected() {
        assert!(
            ModPools::parse("[idle]\nlines = [{ text = \"坏权重\", weight = 0 }]")
                .unwrap_err()
                .contains("weight")
        );
        assert!(
            ModPools::parse("[idle]\nlines = [{ text = \"坏权重\", weight = 101 }]")
                .unwrap_err()
                .contains("weight")
        );

        let dir = std::env::temp_dir().join(format!("voocat-pools-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let big = format!(
            "[idle]\nlines = [\"{}\"]\n",
            "a".repeat(MAX_POOLS_BYTES as usize)
        );
        std::fs::write(dir.join("pools.toml"), big).unwrap();
        let err = ModPools::load_optional(&dir).unwrap_err();
        assert!(err.contains("pools.toml") && err.contains("超过"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
