//! 设置面板 Token 用量统计映射：复用 `runtime::token_usage`，保持四项计数独立不混淆。

use whisker_core::{paths::AppDirs, time::LocalDay};
use whisker_platform::settings::{TokenUsageBucketView, TokenUsageCounts, TokenUsageView};

use crate::runtime::token_usage::{self, TokenUsageSummary, UsageTotals};

fn map_totals(t: UsageTotals) -> TokenUsageCounts {
    TokenUsageCounts {
        requests: t.requests,
        input_tokens: t.input_tokens,
        output_tokens: t.output_tokens,
        cache_read_tokens: t.cache_read_tokens,
        cache_write_tokens: t.cache_write_tokens,
    }
}

/// 将 `TokenUsageSummary` 映射为设置面板展示视图（无记录时返回全零计数）。
pub fn from_summary(summary: &TokenUsageSummary, day: LocalDay) -> TokenUsageView {
    TokenUsageView {
        day_label: day.dashed(),
        today: map_totals(summary.today(day)),
        total: map_totals(summary.total),
        by_provider: summary
            .by_provider
            .iter()
            .map(|b| TokenUsageBucketView {
                key: b.key.clone(),
                counts: map_totals(b.totals),
            })
            .collect(),
        by_model: summary
            .by_model
            .iter()
            .map(|b| TokenUsageBucketView {
                key: b.key.clone(),
                counts: map_totals(b.totals),
            })
            .collect(),
    }
}

/// 从 `AppDirs` 共享目录读取并映射 Token 用量统计视图；缺失或损坏时返回全零默认视图。
pub fn load_view(dirs: &AppDirs, day: LocalDay) -> TokenUsageView {
    let summary = token_usage::load_summary(dirs);
    from_summary(&summary, day)
}
