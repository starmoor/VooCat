//! 结构化大模型 token 用量解析与汇总（兼容 OpenAI、DeepSeek 与 Anthropic 字段）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 单次或累计的结构化 token 用量。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    /// 输入（提示词）token 数。
    pub input_tokens: u64,
    /// 输出（补全）token 数。
    pub output_tokens: u64,
    /// 缓存命中读取的 token 数。
    pub cache_read_tokens: u64,
    /// 缓存创建产生的 token 数。
    pub cache_write_tokens: u64,
}

impl TokenUsage {
    /// 从原始 `usage` JSON 对象提取结构化用量；非对象或全零且无已知字段时返回 `None`。
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let has_known = [
            "prompt_tokens",
            "completion_tokens",
            "input_tokens",
            "output_tokens",
            "prompt_cache_hit_tokens",
            "prompt_cache_miss_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
            "prompt_tokens_details",
        ]
        .iter()
        .any(|k| obj.contains_key(*k));
        if !has_known {
            return None;
        }

        let prompt_tokens = read_u64(obj.get("prompt_tokens"));
        let anthropic_input = read_u64(obj.get("input_tokens"));
        let ds_hit = read_u64(obj.get("prompt_cache_hit_tokens"));
        let ds_miss = read_u64(obj.get("prompt_cache_miss_tokens"));

        let input_tokens = if prompt_tokens > 0 {
            prompt_tokens
        } else if anthropic_input > 0 {
            anthropic_input
        } else {
            ds_hit.saturating_add(ds_miss)
        };

        let completion_tokens = read_u64(obj.get("completion_tokens"));
        let anthropic_output = read_u64(obj.get("output_tokens"));
        let output_tokens = if completion_tokens > 0 {
            completion_tokens
        } else {
            anthropic_output
        };

        let openai_cached = obj
            .get("prompt_tokens_details")
            .and_then(Value::as_object)
            .and_then(|d| d.get("cached_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let anthropic_cache_read = read_u64(obj.get("cache_read_input_tokens"));
        let cache_read_tokens = first_nonzero(&[openai_cached, ds_hit, anthropic_cache_read]);

        let cache_write_tokens = read_u64(obj.get("cache_creation_input_tokens"));

        let usage = Self {
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_write_tokens,
        };
        (!usage.is_empty()).then_some(usage)
    }

    /// 四项统计是否全部为零。
    pub fn is_empty(&self) -> bool {
        self.input_tokens == 0
            && self.output_tokens == 0
            && self.cache_read_tokens == 0
            && self.cache_write_tokens == 0
    }

    /// 输入与输出 token 总和（缓存命中属于输入细分，不重复计入）。
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }

    /// 饱和累加另一份用量，防止长期累计溢出。
    pub fn saturating_add(self, other: Self) -> Self {
        Self {
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
            cache_read_tokens: self
                .cache_read_tokens
                .saturating_add(other.cache_read_tokens),
            cache_write_tokens: self
                .cache_write_tokens
                .saturating_add(other.cache_write_tokens),
        }
    }
}

fn read_u64(v: Option<&Value>) -> u64 {
    v.and_then(Value::as_u64).unwrap_or(0)
}

fn first_nonzero(values: &[u64]) -> u64 {
    values.iter().copied().find(|&v| v > 0).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::TokenUsage;

    #[test]
    fn parses_openai_deepseek_and_anthropic_usage() {
        let openai = TokenUsage::from_value(&json!({
            "prompt_tokens": 120,
            "completion_tokens": 45,
            "prompt_tokens_details": {"cached_tokens": 80}
        }))
        .unwrap();
        assert_eq!(
            openai,
            TokenUsage {
                input_tokens: 120,
                output_tokens: 45,
                cache_read_tokens: 80,
                cache_write_tokens: 0,
            }
        );
        assert_eq!(openai.total_tokens(), 165);

        let deepseek = TokenUsage::from_value(&json!({
            "prompt_cache_hit_tokens": 60,
            "prompt_cache_miss_tokens": 40,
            "completion_tokens": 12
        }))
        .unwrap();
        assert_eq!(
            deepseek,
            TokenUsage {
                input_tokens: 100,
                output_tokens: 12,
                cache_read_tokens: 60,
                cache_write_tokens: 0,
            }
        );

        let anthropic = TokenUsage::from_value(&json!({
            "input_tokens": 200,
            "output_tokens": 30,
            "cache_read_input_tokens": 150,
            "cache_creation_input_tokens": 50
        }))
        .unwrap();
        assert_eq!(
            anthropic,
            TokenUsage {
                input_tokens: 200,
                output_tokens: 30,
                cache_read_tokens: 150,
                cache_write_tokens: 50,
            }
        );
    }

    #[test]
    fn rejects_empty_or_unknown_and_saturates() {
        assert_eq!(TokenUsage::from_value(&json!({"total_tokens": 9})), None);
        assert_eq!(TokenUsage::from_value(&json!("bad")), None);
        assert_eq!(
            TokenUsage::from_value(&json!({"prompt_tokens": 0, "completion_tokens": 0})),
            None
        );
        let max = TokenUsage {
            input_tokens: u64::MAX,
            output_tokens: 1,
            cache_read_tokens: u64::MAX,
            cache_write_tokens: 0,
        };
        let sum = max.saturating_add(TokenUsage {
            input_tokens: 10,
            output_tokens: 2,
            cache_read_tokens: 5,
            cache_write_tokens: 3,
        });
        assert_eq!(sum.input_tokens, u64::MAX);
        assert_eq!(sum.output_tokens, 3);
        assert_eq!(sum.cache_read_tokens, u64::MAX);
        assert_eq!(sum.cache_write_tokens, 3);
    }
}
