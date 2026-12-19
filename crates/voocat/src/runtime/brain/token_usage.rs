//! 运行时 token 用量轻量持久化与只读汇总查询（按总量、按日、按服务商、按模型）。
//! 子模块导航：累计与汇总数据结构 `types`、持久化聚合与坏文件恢复单测 `tests`。

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use whisker_core::{paths::AppDirs, time::LocalDay};
use whisker_llm::TokenUsage;

use crate::settings::atomic_write;

mod types;
pub use types::{TokenUsageSummary, UsageBucket, UsageTotals};

#[cfg(test)]
mod tests;

/// 持久化格式版本号。
const SCHEMA_VERSION: u32 = 1;
/// 持久化文件名（保存在 `shared` 目录下，供多实例共享统计）。
const FILE_NAME: &str = "token-usage.json";
/// 单文件读取上限（1 MiB），防止异常大文件拖慢启动。
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// 细粒度桶条目上限，超出时淘汰最旧/字典序靠前的键，保留终生 `total`。
const MAX_BUCKETS: usize = 2048;
/// 服务商与模型标识清洗后的最大字符数。
const MAX_LABEL_CHARS: usize = 80;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UsageStore {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    total: UsageTotals,
    /// 键格式：`<YYYY-MM-DD>\t<provider>\t<model>`。
    #[serde(default)]
    buckets: BTreeMap<String, UsageTotals>,
}

fn default_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for UsageStore {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            total: UsageTotals::default(),
            buckets: BTreeMap::new(),
        }
    }
}

/// 返回默认 token 用量持久化文件路径。
pub fn path(dirs: &AppDirs) -> PathBuf {
    dirs.shared_dir().join(FILE_NAME)
}

/// 在默认共享目录下记录一次非空 token 用量（空用量静默跳过，损坏文件自动重置）。
pub fn record(
    dirs: &AppDirs,
    day: LocalDay,
    provider: &str,
    model: &str,
    usage: TokenUsage,
) -> io::Result<()> {
    record_at(&path(dirs), day, provider, model, usage)
}

/// 在指定路径记录一次非空 token 用量（拒绝符号链接，采用原子替换落盘）。
pub fn record_at(
    file: &Path,
    day: LocalDay,
    provider: &str,
    model: &str,
    usage: TokenUsage,
) -> io::Result<()> {
    if usage.is_empty() {
        return Ok(());
    }
    ensure_not_symlink(file)?;
    let mut store = load_store_tolerant(file);
    store.version = SCHEMA_VERSION;
    store.total.add_usage(usage);
    let key = format!(
        "{}\t{}\t{}",
        day.dashed(),
        sanitize_label(provider),
        sanitize_label(model)
    );
    store.buckets.entry(key).or_default().add_usage(usage);
    while store.buckets.len() > MAX_BUCKETS {
        let _ = store.buckets.pop_first();
    }
    let bytes = serde_json::to_vec(&store)
        .map_err(|e| io::Error::other(format!("序列化 token 用量失败：{e}")))?;
    atomic_write(file, &bytes)
}

/// 从默认共享目录读取 token 用量汇总；缺失或损坏时返回全零默认汇总，绝不阻塞启动。
pub fn load_summary(dirs: &AppDirs) -> TokenUsageSummary {
    load_summary_from(&path(dirs))
}

/// 从指定路径读取 token 用量汇总；缺失、超限、符号链接或损坏时返回全零默认汇总。
pub fn load_summary_from(file: &Path) -> TokenUsageSummary {
    let store = load_store_tolerant(file);
    let mut day_map: BTreeMap<String, UsageTotals> = BTreeMap::new();
    let mut provider_map: BTreeMap<String, UsageTotals> = BTreeMap::new();
    let mut model_map: BTreeMap<String, UsageTotals> = BTreeMap::new();

    for (raw_key, totals) in store.buckets {
        let mut parts = raw_key.splitn(3, '\t');
        let day = parts.next().unwrap_or("");
        let provider = parts.next().unwrap_or("unknown");
        let model = parts.next().unwrap_or("unknown");
        if !day.is_empty() {
            day_map
                .entry(day.to_string())
                .or_default()
                .add_totals(totals);
        }
        provider_map
            .entry(sanitize_label(provider))
            .or_default()
            .add_totals(totals);
        model_map
            .entry(sanitize_label(model))
            .or_default()
            .add_totals(totals);
    }

    let by_day = day_map
        .into_iter()
        .map(|(key, totals)| UsageBucket { key, totals })
        .collect();
    let mut by_provider: Vec<UsageBucket> = provider_map
        .into_iter()
        .map(|(key, totals)| UsageBucket { key, totals })
        .collect();
    let mut by_model: Vec<UsageBucket> = model_map
        .into_iter()
        .map(|(key, totals)| UsageBucket { key, totals })
        .collect();

    let by_volume_desc = |a: &UsageBucket, b: &UsageBucket| {
        b.totals
            .total_tokens()
            .cmp(&a.totals.total_tokens())
            .then_with(|| a.key.cmp(&b.key))
    };
    by_provider.sort_by(by_volume_desc);
    by_model.sort_by(by_volume_desc);

    TokenUsageSummary {
        total: store.total,
        by_day,
        by_provider,
        by_model,
    }
}

fn ensure_not_symlink(file: &Path) -> io::Result<()> {
    match fs::symlink_metadata(file) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "拒绝操作指向符号链接的 token 用量记录",
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn load_store_tolerant(file: &Path) -> UsageStore {
    let Ok(meta) = fs::symlink_metadata(file) else {
        return UsageStore::default();
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return UsageStore::default();
    }
    let Ok(bytes) = fs::read(file) else {
        return UsageStore::default();
    };
    serde_json::from_slice::<UsageStore>(&bytes)
        .ok()
        .filter(|s| s.version == SCHEMA_VERSION)
        .unwrap_or_default()
}

fn sanitize_label(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control() && *c != '\t')
        .take(MAX_LABEL_CHARS)
        .collect();
    if cleaned.is_empty() {
        "unknown".into()
    } else {
        cleaned
    }
}
