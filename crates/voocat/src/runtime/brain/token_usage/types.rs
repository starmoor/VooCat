//! token 用量数据结构：累计用量、分组桶与只读汇总视图。

use serde::{Deserialize, Serialize};
use whisker_core::time::LocalDay;
use whisker_llm::TokenUsage;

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
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }

    pub(super) fn add_usage(&mut self, usage: TokenUsage) {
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

    pub(super) fn add_totals(&mut self, other: UsageTotals) {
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageBucket {
    pub key: String,
    pub totals: UsageTotals,
}

/// 只读 token 用量汇总视图。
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
    pub fn today(&self, day: LocalDay) -> UsageTotals {
        let key = day.dashed();
        self.by_day
            .iter()
            .find(|b| b.key == key)
            .map_or_else(UsageTotals::default, |b| b.totals)
    }
}
