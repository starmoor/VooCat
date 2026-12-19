//! `voocat settings` 参数解析、LLM 配置草稿校验与单元测试。

use std::io;

use crate::cli::usage;

pub(super) fn parse_bool(flag: &str, raw: &str) -> Result<bool, io::Error> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "1" | "yes" => Ok(true),
        "false" | "off" | "0" | "no" => Ok(false),
        _ => Err(usage(format!("--{flag} 只认 on|off 或 true|false：{raw}"))),
    }
}

/// 在写入 `settings.toml` 或更新自启之前先校验 LLM 配置，避免半截落盘。
pub(super) fn validate_llm_draft(llm: &crate::llm_config::LlmConfig) -> io::Result<()> {
    let provider = llm.provider.trim().to_ascii_lowercase();
    if !provider.is_empty()
        && !matches!(
            provider.as_str(),
            "glm" | "zhipu" | "bigmodel" | "deepseek" | "custom"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("不认识的服务商 {provider}，可用 deepseek、glm、custom"),
        ));
    }
    if let Some(base) = llm
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        whisker_llm::provider::parse_base_url(base)
            .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    }
    Ok(())
}

pub(super) fn parse_shadow_style(raw: &str) -> io::Result<crate::settings::ShadowStyleSetting> {
    crate::settings::ShadowStyleSetting::parse(raw)
        .ok_or_else(|| usage(format!("--shadow-style 只认 dark|neutral_halo：{raw}")))
}

#[cfg(test)]
mod tests {
    use super::parse_shadow_style;
    use crate::settings::ShadowStyleSetting;

    #[test]
    fn parse_shadow_style_accepts_known_and_rejects_invalid() {
        assert_eq!(
            parse_shadow_style("dark").unwrap(),
            ShadowStyleSetting::Dark
        );
        assert_eq!(
            parse_shadow_style(" Neutral_Halo ").unwrap(),
            ShadowStyleSetting::NeutralHalo
        );
        let err = parse_shadow_style("glow").unwrap_err();
        assert!(err.to_string().contains("shadow-style"));
        assert!(err.to_string().contains("dark|neutral_halo"));
    }
}
