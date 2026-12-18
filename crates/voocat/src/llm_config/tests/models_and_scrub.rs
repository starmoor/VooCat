//! 大模型配置默认保存、模型拉取密钥复用防护与日志脱敏回归测试。

use super::no_key;
use crate::llm_config::{
    LlmConfig, format_list_models_error, key_at, load_raw, resolve, resolve_models_provider, save,
    scrub_key,
};
use whisker_core::paths::AppDirs;

#[test]
fn save_defaults_empty_provider_to_deepseek_and_keeps_glm_aliases() {
    let dir = std::env::temp_dir().join(format!("voocat-llm-default-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };

    save(
        &dirs,
        &LlmConfig {
            enabled: Some(true),
            provider: "  ".into(),
            api_key: Some("sk-ds".into()),
            ..LlmConfig::default()
        },
        false,
    )
    .unwrap();
    assert_eq!(load_raw(&dirs).unwrap().provider, "deepseek");

    // 已禁用且未写 provider 时不强行改写为 deepseek。
    save(
        &dirs,
        &LlmConfig {
            enabled: Some(false),
            provider: String::new(),
            ..LlmConfig::default()
        },
        false,
    )
    .unwrap();
    assert_eq!(load_raw(&dirs).unwrap().provider, "");

    // 既有 glm / zhipu / bigmodel 配置保持向后兼容。
    for alias in ["glm", "zhipu", "bigmodel"] {
        let cfg = LlmConfig {
            enabled: Some(true),
            provider: alias.into(),
            api_key: Some("sk-z".into()),
            ..LlmConfig::default()
        };
        let resolved = resolve(cfg, no_key, "llm.toml").unwrap().unwrap();
        assert_eq!(resolved.provider.name, "glm", "alias={alias}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolve_models_provider_guards_saved_key_reuse_and_formats_errors() {
    use whisker_llm::client::LlmError;

    let (http, https) = ("http", "https");
    let local_a = format!("{http}://127.0.0.1:9001/v1");
    let local_a_slash = format!("{local_a}/");
    let local_b = format!("{http}://127.0.0.1:9002/v1");
    let mirror = format!("{https}://mirror.example.invalid/v1");

    let dir = std::env::temp_dir().join(format!("voocat-llm-models-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    save(
        &dirs,
        &LlmConfig {
            enabled: Some(true),
            provider: "zhipu".into(),
            api_key: Some("sk-saved-glm".into()),
            ..LlmConfig::default()
        },
        false,
    )
    .unwrap();

    // 规范化供应商与官方地址一致时，留空密钥可复用。
    let p = resolve_models_provider(Some(&dirs), "glm", "", "").unwrap();
    assert_eq!(p.name, "glm");
    assert_eq!(p.api_key, "sk-saved-glm");

    // 改用镜像地址时绝不泄露已保存的 GLM 密钥；自定义缺地址时提示填写接口地址。
    let err = resolve_models_provider(Some(&dirs), "glm", &mirror, "").unwrap_err();
    assert!(err.contains("API 密钥"), "{err}");
    let err = resolve_models_provider(None, "custom", "", "sk-c").unwrap_err();
    assert!(err.contains("接口地址"), "{err}");

    // 显式自定义配置：改写地址后拒绝复用旧自定义密钥。
    save(
        &dirs,
        &LlmConfig {
            enabled: Some(true),
            provider: "custom".into(),
            base_url: Some(local_a.clone()),
            api_key: Some("sk-custom-old".into()),
            ..LlmConfig::default()
        },
        false,
    )
    .unwrap();
    let p = resolve_models_provider(Some(&dirs), "custom", &local_a_slash, "").unwrap();
    assert_eq!(p.api_key, "sk-custom-old");
    assert!(resolve_models_provider(Some(&dirs), "custom", &local_b, "").is_err());
    // 传 dirs = None 时即使本地有配置也不复用。
    assert!(resolve_models_provider(None, "custom", &local_a, "").is_err());

    assert!(
        format_list_models_error(&LlmError::Transport("request timed out".into())).contains("超时")
    );
    assert!(
        format_list_models_error(&LlmError::Transport("connection refused".into()))
            .contains("网络")
    );
    assert!(format_list_models_error(&LlmError::Status(401, String::new())).contains("密钥"));
    assert!(format_list_models_error(&LlmError::Status(403, String::new())).contains("密钥"));
    assert!(format_list_models_error(&LlmError::Status(404, String::new())).contains("不支持"));
    assert!(format_list_models_error(&LlmError::Status(405, String::new())).contains("不支持"));
    assert!(format_list_models_error(&LlmError::Status(501, String::new())).contains("不支持"));
    assert!(format_list_models_error(&LlmError::Status(429, String::new())).contains("频繁"));
    assert!(format_list_models_error(&LlmError::Status(502, String::new())).contains("502"));
    assert!(format_list_models_error(&LlmError::Invalid("bad json".into())).contains("无法解析"));
    assert!(format_list_models_error(&LlmError::Stream("eof".into())).contains("手动输入"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn debug_redacts_base_url_and_scrub_handles_quoted_or_bare_keys() {
    let (s, h) = ("https", "api.example.invalid");
    let cfg = LlmConfig {
        provider: "custom".into(),
        api_key: Some("raw-secret-123".into()),
        base_url: Some(format!("{s}://alice:pw99@{h}/v1?api_key=qsecret")),
        ..LlmConfig::default()
    };
    let dbg = format!("{cfg:?}");
    assert!(dbg.contains(h), "{dbg}");
    for bad in ["raw-secret-123", "alice", "pw99", "qsecret"] {
        assert!(!dbg.contains(bad), "leaked {bad} in {dbg}");
    }
    let bare = "provider = \"glm\"\nsecret_without_equals\n";
    let start = bare.find("secret").unwrap();
    assert_eq!(key_at(bare, &(start..start + 6)), None);
    let quoted_toml =
        "\"api_key\" = \"sk-dq-123456\"\n'api_key' = 9876543210\nother_api_key = \"keep-me\"\n";
    let scrubbed = scrub_key("sk-dq-123456 9876543210 keep-me", quoted_toml);
    assert_eq!(scrubbed, "<key> <key> keep-me");
}
