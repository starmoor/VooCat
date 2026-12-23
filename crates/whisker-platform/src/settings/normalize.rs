//! 设置面板表单保存时的纯逻辑归一化与校验辅助：番茄钟时长、模型供应商与数据目录比较。

/// 解析番茄钟分钟数输入：解析失败回落默认值，并钳位到内核合法区间。
pub fn parse_pomodoro_minutes(raw: &str, default_mins: u16) -> u16 {
    raw.trim().parse::<u16>().unwrap_or(default_mins).clamp(
        whisker_core::pomodoro::MIN_MINUTES,
        whisker_core::pomodoro::MAX_MINUTES,
    )
}

fn is_glm_alias(s: &str) -> bool {
    s.eq_ignore_ascii_case("glm")
        || s.eq_ignore_ascii_case("zhipu")
        || s.eq_ignore_ascii_case("bigmodel")
}

/// 将模型供应商标识映射到分段控件下标：`0` DeepSeek、`1` GLM/智谱、`2` 自定义。
pub fn provider_index(provider: &str) -> usize {
    let trimmed = provider.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("deepseek") {
        0
    } else if is_glm_alias(trimmed) {
        1
    } else {
        2
    }
}

/// 按分段控件下标与初始配置还原模型供应商名称，保留原有别名或自定义供应商标识。
pub fn resolve_provider(idx: usize, initial: &str) -> String {
    let trimmed = initial.trim();
    match idx {
        0 => "deepseek".to_string(),
        1 => {
            if trimmed.eq_ignore_ascii_case("zhipu") || trimmed.eq_ignore_ascii_case("bigmodel") {
                trimmed.to_string()
            } else {
                "glm".to_string()
            }
        }
        _ => {
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("deepseek")
                && !is_glm_alias(trimmed)
            {
                trimmed.to_string()
            } else {
                "custom".to_string()
            }
        }
    }
}

fn normalize_data_dir(s: &str) -> String {
    let mut out = s.trim().replace('/', "\\");
    while out.len() > 1 && out.ends_with('\\') {
        let b = out.as_bytes();
        if b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            break;
        }
        out.pop();
    }
    out
}

/// 忽略斜杠方向、尾部多余反斜杠与 ASCII 大小写，判断两个数据目录路径是否指向同一位置。
pub fn same_data_dir(a: &str, b: &str) -> bool {
    normalize_data_dir(a).eq_ignore_ascii_case(&normalize_data_dir(b))
}

#[cfg(test)]
mod tests {
    use super::{parse_pomodoro_minutes, provider_index, resolve_provider, same_data_dir};

    #[test]
    fn parse_pomodoro_minutes_falls_back_and_clamps() {
        assert_eq!(parse_pomodoro_minutes("", 25), 25);
        assert_eq!(parse_pomodoro_minutes("  abc ", 5), 5);
        assert_eq!(parse_pomodoro_minutes("0", 25), 1);
        assert_eq!(parse_pomodoro_minutes("500", 5), 180);
        assert_eq!(parse_pomodoro_minutes(" 45 ", 25), 45);
    }

    #[test]
    fn same_data_dir_normalizes_slashes_case_and_drive_root() {
        assert!(same_data_dir(r" C:\Data\VooCat\ ", "c:/data/voocat"));
        assert!(same_data_dir(r"C:\\", r"c:/"));
        assert!(same_data_dir(r"D:\", r"d:\"));
        assert!(!same_data_dir(r"C:\", r"C:\a"));
        assert!(!same_data_dir(r"C:\a", r"D:\a"));
    }

    #[test]
    fn provider_roundtrip_preserves_custom_and_unknown() {
        assert_eq!(provider_index(""), 0);
        assert_eq!(provider_index("DeepSeek"), 0);
        assert_eq!(provider_index("glm"), 1);
        assert_eq!(provider_index("zhipu"), 1);
        assert_eq!(provider_index("BigModel"), 1);
        assert_eq!(provider_index("custom"), 2);
        assert_eq!(provider_index("openai-compat"), 2);
        assert_eq!(resolve_provider(2, "custom"), "custom");
        assert_eq!(resolve_provider(2, "openai-compat"), "openai-compat");
        assert_eq!(resolve_provider(2, "deepseek"), "custom");
        assert_eq!(resolve_provider(2, "glm"), "custom");
        assert_eq!(resolve_provider(2, "zhipu"), "custom");
        assert_eq!(resolve_provider(0, "custom"), "deepseek");
        assert_eq!(resolve_provider(1, "custom"), "glm");
        assert_eq!(resolve_provider(1, "zhipu"), "zhipu");
        assert_eq!(resolve_provider(1, "BigModel"), "BigModel");
    }
}
