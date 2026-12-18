//! 设置面板 Token 用量统计的数据契约与多行文本格式化辅助（四项分项展示，不含合并混淆）。

use std::sync::Arc;

/// 某维度的请求数与四项独立 Token 计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsageCounts {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

impl TokenUsageCounts {
    /// 仅输入与输出 Token 之和（不包含 `cache_read_tokens` 与 `cache_write_tokens`）。
    pub const fn io_total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// 按单个服务商或模型分组的 Token 用量条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenUsageBucketView {
    pub key: String,
    pub counts: TokenUsageCounts,
}

/// 设置面板展示的 Token 用量只读快照（今日、累计及简要分项明细）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenUsageView {
    /// 本地日期标签（`YYYY-MM-DD`），为空时显示 `今日`。
    pub day_label: String,
    pub today: TokenUsageCounts,
    pub total: TokenUsageCounts,
    pub by_provider: Vec<TokenUsageBucketView>,
    pub by_model: Vec<TokenUsageBucketView>,
}

/// 供设置面板刷新 Token 用量快照的只读回调（打开前注入、关闭后清空）。
pub type TokenUsageLoader = Arc<dyn Fn() -> TokenUsageView + Send + Sync>;

/// 将 `TokenUsageView` 格式化为适合 Win32 静态文本框展示的 `\r\n` 分隔文本。
/// 严格把 `in / out / cache_read / cache_write` 四项分开展示，并附请求数与 `in+out`。
pub fn format_token_usage_text(view: &TokenUsageView) -> String {
    let day_hdr = if view.day_label.trim().is_empty() {
        "今日".to_string()
    } else {
        format!("今日（{}）", view.day_label.trim())
    };
    let mut lines = vec![
        format!(
            "{day_hdr} · {} 次请求（in+out {}）",
            view.today.requests,
            view.today.io_total()
        ),
        format!(
            "  in {}  out {}",
            view.today.input_tokens, view.today.output_tokens
        ),
        format!(
            "  cache_read {}  cache_write {}",
            view.today.cache_read_tokens, view.today.cache_write_tokens
        ),
        format!(
            "累计 · {} 次请求（in+out {}）",
            view.total.requests,
            view.total.io_total()
        ),
        format!(
            "  in {}  out {}",
            view.total.input_tokens, view.total.output_tokens
        ),
        format!(
            "  cache_read {}  cache_write {}",
            view.total.cache_read_tokens, view.total.cache_write_tokens
        ),
    ];
    append_buckets(&mut lines, "按服务商", &view.by_provider, 3);
    append_buckets(&mut lines, "按模型", &view.by_model, 3);
    lines.join("\r\n")
}

fn append_buckets(
    lines: &mut Vec<String>,
    title: &str,
    buckets: &[TokenUsageBucketView],
    limit: usize,
) {
    if buckets.is_empty() {
        lines.push(format!("{title}：暂无记录"));
        return;
    }
    lines.push(format!("{title}："));
    for bucket in buckets.iter().take(limit) {
        let c = bucket.counts;
        lines.push(format!(
            "  {} · {}次 | in {} / out {} / cr {} / cw {}",
            bucket.key,
            c.requests,
            c.input_tokens,
            c.output_tokens,
            c.cache_read_tokens,
            c.cache_write_tokens
        ));
    }
}
