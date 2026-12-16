//! 运行时 token 用量轻量持久化与只读汇总查询（按总量、按日、按服务商、按模型）。

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use whisker_core::{paths::AppDirs, time::LocalDay};
use whisker_llm::TokenUsage;

use crate::settings::atomic_write;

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

/// 某维度的累计用量与请求次数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageTotals {
    #[serde(default)]
    pub requests: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
}

impl UsageTotals {
    /// 输入与输出 token 总和。
    #[allow(dead_code)]
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }

    fn add_usage(&mut self, usage: TokenUsage) {
        self.requests = self.requests.saturating_add(1);
        self.input_tokens = self.input_tokens.saturating_add(usage.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(usage.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(usage.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(usage.cache_write_tokens);
    }

    fn add_totals(&mut self, other: UsageTotals) {
        self.requests = self.requests.saturating_add(other.requests);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
    }
}

/// 按单个维度键分组的汇总条目（供设置页或只读查询展示）。
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageBucket {
    pub key: String,
    pub totals: UsageTotals,
}

/// 只读 token 用量汇总视图。
#[allow(dead_code)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsageSummary {
    pub total: UsageTotals,
    /// 按 `YYYY-MM-DD` 升序排列。
    pub by_day: Vec<UsageBucket>,
    /// 按总 token 数降序、键名升序排列。
    pub by_provider: Vec<UsageBucket>,
    /// 按总 token 数降序、键名升序排列。
    pub by_model: Vec<UsageBucket>,
}

impl TokenUsageSummary {
    /// 查询指定本地日期的累计用量；无记录时返回全零。
    #[allow(dead_code)]
    pub fn today(&self, day: LocalDay) -> UsageTotals {
        let key = day.dashed();
        self.by_day
            .iter()
            .find(|b| b.key == key)
            .map_or_else(UsageTotals::default, |b| b.totals)
    }
}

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
#[allow(dead_code)]
pub fn load_summary(dirs: &AppDirs) -> TokenUsageSummary {
    load_summary_from(&path(dirs))
}

/// 从指定路径读取 token 用量汇总；缺失、超限、符号链接或损坏时返回全零默认汇总。
#[allow(dead_code)]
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    fn temp_file(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "voocat-token-usage-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        dir.join(FILE_NAME)
    }

    #[test]
    fn records_aggregates_and_ignores_empty() {
        let file = temp_file("agg");
        let day1 = LocalDay(20261218);
        let day2 = LocalDay(20261219);
        assert_eq!(load_summary_from(&file), TokenUsageSummary::default());

        record_at(
            &file,
            day1,
            "deepseek",
            "deepseek-chat",
            TokenUsage::default(),
        )
        .unwrap();
        assert!(!file.exists(), "空用量不应创建记录文件");

        record_at(
            &file,
            day1,
            "deepseek\n",
            "deepseek-chat",
            TokenUsage {
                input_tokens: 100,
                output_tokens: 20,
                cache_read_tokens: 60,
                cache_write_tokens: 0,
            },
        )
        .unwrap();
        record_at(
            &file,
            day1,
            "deepseek",
            "deepseek-chat",
            TokenUsage {
                input_tokens: 50,
                output_tokens: 10,
                cache_read_tokens: 20,
                cache_write_tokens: 0,
            },
        )
        .unwrap();
        record_at(
            &file,
            day2,
            "   ",
            "glm-4",
            TokenUsage {
                input_tokens: 300,
                output_tokens: 100,
                cache_read_tokens: 0,
                cache_write_tokens: 40,
            },
        )
        .unwrap();

        let summary = load_summary_from(&file);
        assert_eq!(summary.total.requests, 3);
        assert_eq!(summary.total.input_tokens, 450);
        assert_eq!(summary.total.output_tokens, 130);
        assert_eq!(summary.total.cache_read_tokens, 80);
        assert_eq!(summary.total.cache_write_tokens, 40);
        assert_eq!(summary.total.total_tokens(), 580);
        assert_eq!(summary.today(day1).total_tokens(), 180);
        assert_eq!(summary.today(day2).total_tokens(), 400);
        assert_eq!(summary.by_provider[0].key, "unknown");
        assert_eq!(summary.by_provider[1].key, "deepseek");
        assert_eq!(summary.by_model[0].key, "glm-4");
        assert_eq!(summary.by_model[1].key, "deepseek-chat");
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn corrupt_file_recovers_silently() {
        let file = temp_file("corrupt");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"{not valid json").unwrap();
        assert_eq!(load_summary_from(&file), TokenUsageSummary::default());

        record_at(
            &file,
            LocalDay(20261218),
            "glm",
            "glm-4.5",
            TokenUsage {
                input_tokens: 10,
                output_tokens: 5,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
        )
        .unwrap();
        assert_eq!(load_summary_from(&file).total.total_tokens(), 15);
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }
}
