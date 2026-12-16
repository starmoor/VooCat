//! 大模型配置加载、环境变量预设回退与密钥校验单元测试。

use super::*;

fn no_key(_: &str) -> Option<String> {
    None
}

#[test]
fn config_parses_with_defaults() {
    let config: LlmConfig = toml::from_str("provider = \"deepseek\"\n").unwrap();
    assert_eq!(config.provider, "deepseek");
    assert_eq!(config.enabled, None);
    assert!(config.model.is_none());
}

#[test]
fn unknown_field_is_an_error_so_typos_do_not_hide() {
    assert!(toml::from_str::<LlmConfig>("provider = \"glm\"\nmodle = \"x\"").is_err());
}

#[test]
fn parse_errors_do_not_echo_the_offending_line() {
    // 这条消息会进实例日志。toml 自己的 Display 带着出错整行的原文，那一行是 api_key 时 key 就跟着出去。
    let dup = "provider = \"glm\"\napi_key = \"sk-secret-0123456789\"\napi_key = \"sk-secret-0123456789\"\n";
    let error = toml::from_str::<LlmConfig>(dup).unwrap_err();
    assert!(
        error.to_string().contains("sk-secret"),
        "前提不成立：toml 的 Display 已经不带原文，这项防护可以撤"
    );
    let brief = toml_brief(&error, dup);
    assert!(!brief.contains("sk-secret"), "{brief}");
    assert!(brief.contains("api_key"), "要说清是哪个键出了问题：{brief}");
    // 漏了引号的 key 也一样，只报行列与原因。
    let bare = "provider = \"glm\"\napi_key = sk-secret-0123456789\n";
    let error = toml::from_str::<LlmConfig>(bare).unwrap_err();
    let brief = toml_brief(&error, bare);
    assert!(!brief.contains("sk-secret"), "{brief}");
    // 类型写错的 key：serde 的原因带着值，照样要抹掉。
    let numeric = "provider = \"glm\"\napi_key = 123456789012345\n";
    let error = toml::from_str::<LlmConfig>(numeric).unwrap_err();
    let brief = toml_brief(&error, numeric);
    assert!(!brief.contains("123456789012345"), "{brief}");
    // 行尾带注释时同样能正确截出并抹掉密钥（引号内外的注释均不受干扰）。
    let commented = "provider = \"glm\"\napi_key = 987654321098765 # note\n";
    let error = toml::from_str::<LlmConfig>(commented).unwrap_err();
    let brief = toml_brief(&error, commented);
    assert!(!brief.contains("987654321098765"), "{brief}");
    assert_eq!(
        scrub_key(
            "bad sk-in-quotes-123 and sk-single-456",
            "api_key = \"sk-in-quotes-123\" # my key\napi_key = 'sk-single-456' # other\n"
        ),
        "bad <key> and <key>"
    );
    // 字段写错时指出行号与字段名，改起来不用猜。
    let typo = "provider = \"glm\"\nmodle = \"x\"\n";
    let error = toml::from_str::<LlmConfig>(typo).unwrap_err();
    let brief = toml_brief(&error, typo);
    assert!(
        brief.contains("modle") && brief.contains("第 2 行"),
        "{brief}"
    );
    // 走一遍 load：实例日志里记的就是它交出来的这句。
    let dir = std::env::temp_dir().join(format!("voocat-llm-leak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    std::fs::create_dir_all(dirs.config_dir()).unwrap();
    std::fs::write(dirs.config_dir().join("llm.toml"), dup).unwrap();
    let err = load(&dirs).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(!err.to_string().contains("sk-secret"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn disabled_wins_even_without_a_key() {
    let config: LlmConfig = toml::from_str("enabled = false\n").unwrap();
    assert_eq!(resolve(config, no_key, "llm.toml").unwrap(), None);
}

#[test]
fn unknown_provider_is_reported_before_the_missing_key() {
    let config: LlmConfig = toml::from_str("provider = \"openai\"\n").unwrap();
    let err = resolve(config, no_key, "llm.toml").unwrap_err();
    assert!(err.to_string().contains("不认识的服务商 openai"));
}

#[test]
fn missing_key_names_the_environment_variable() {
    let config: LlmConfig = toml::from_str("provider = \"deepseek\"\n").unwrap();
    let err = resolve(config, no_key, "llm.toml").unwrap_err();
    assert!(err.to_string().contains("DEEPSEEK_API_KEY"), "{err}");
}

#[test]
fn key_comes_from_the_file_first_then_the_environment() {
    let config: LlmConfig =
        toml::from_str("provider = \"GLM\"\napi_key = \" file-key \"\n").unwrap();
    let llm = resolve(
        config,
        |_| panic!("文件里有 key 就不该去找环境变量"),
        "llm.toml",
    )
    .unwrap()
    .unwrap();
    assert_eq!(llm.provider.api_key, "file-key");
    assert_eq!(llm.provider.model, whisker_llm::provider::GLM_DEFAULT_MODEL);
    assert_eq!(llm.source, "llm.toml");

    let config: LlmConfig = toml::from_str("provider = \"glm\"\n").unwrap();
    let llm = resolve(
        config,
        |name| (name == "glm").then(|| "env-key".to_string()),
        "llm.toml",
    )
    .unwrap()
    .unwrap();
    assert_eq!(llm.provider.api_key, "env-key");
    // 文件里写空 key 等于没写。
    let config: LlmConfig = toml::from_str("provider = \"glm\"\napi_key = \"  \"\n").unwrap();
    let llm = resolve(config, |_| Some("env-key".to_string()), "llm.toml")
        .unwrap()
        .unwrap();
    assert_eq!(llm.provider.api_key, "env-key");
}

#[test]
fn model_and_base_url_override_the_preset() {
    let config: LlmConfig = toml::from_str(
        "provider = \"deepseek\"\napi_key = \"k\"\nmodel = \"deepseek-chat\"\nbase_url = \"https://example.com/v1/\"\n",
    )
    .unwrap();
    let llm = resolve(config, no_key, "llm.toml").unwrap().unwrap();
    assert_eq!(llm.provider.model, "deepseek-chat");
    assert_eq!(llm.provider.base_url, "https://example.com/v1");
    // 地址写错的每一种都在这里拦下，并说清是哪里不对，不留到请求时才报一句看不懂的网络错误。
    for (base, expected) in [
        ("example.com", "开头"),
        ("https://exa mple.com", "空白"),
        ("https:///v1", "主机名"),
        ("https://example.com/v1?key=1", "?"),
        ("https://例.com", "主机名里有"),
    ] {
        let config: LlmConfig = toml::from_str(&format!(
            "provider = \"deepseek\"\napi_key = \"k\"\nbase_url = \"{base}\"\n"
        ))
        .unwrap();
        let err = resolve(config, no_key, "llm.toml").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains(expected), "{base} -> {err}");
    }
    // 自建的本地明文服务可以，大小写与末尾斜杠都规范掉。
    let config: LlmConfig = toml::from_str(
        "provider = \"deepseek\"\napi_key = \"k\"\nbase_url = \" HTTP://127.0.0.1:8000/v1/ \"\n",
    )
    .unwrap();
    let llm = resolve(config, no_key, "llm.toml").unwrap().unwrap();
    assert_eq!(llm.provider.base_url, "http://127.0.0.1:8000/v1");
}

#[test]
fn the_file_wins_over_the_environment() {
    // 文件里明写了 enabled = false，环境里就算有 key 也不用。
    let config: LlmConfig = toml::from_str("enabled = false\n").unwrap();
    assert_eq!(
        resolve(config, |_| panic!("关掉了就不该去看环境变量"), "llm.toml").unwrap(),
        None
    );
    // 没写 provider 就直说没写，不是“不认识的服务商”后面空着。
    let config: LlmConfig = toml::from_str("api_key = \"k\"\n").unwrap();
    let err = resolve(config, no_key, "llm.toml").unwrap_err();
    assert!(err.to_string().contains("没写 provider"), "{err}");
}

#[test]
fn debug_output_never_shows_the_key() {
    let config: LlmConfig =
        toml::from_str("provider = \"glm\"\napi_key = \"sk-secret-123456\"\n").unwrap();
    let text = format!("{config:?}");
    assert!(text.contains("glm"), "{text}");
    assert!(!text.contains("sk-secret"), "{text}");
    let plain: LlmConfig = toml::from_str("provider = \"glm\"\n").unwrap();
    assert!(format!("{plain:?}").contains("api_key: None"));
}

#[test]
fn choose_tells_disabled_apart_from_missing() {
    let dir = std::env::temp_dir().join(format!("voocat-llm-choose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    std::fs::create_dir_all(dirs.config_dir()).unwrap();
    // 什么都没写。环境里有没有 key 不归测试管，所以这里只验不报错。
    assert!(choose(&dirs).is_ok());
    // 配置文件明说关掉，就算环境里有 key 也不启用。
    std::fs::write(dirs.config_dir().join("llm.toml"), "enabled = false\n").unwrap();
    assert_eq!(choose(&dirs).unwrap(), Choice::Disabled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn environment_alone_enables_deepseek_first() {
    let llm = from_env(|name| (name == "glm").then(|| "k".to_string())).unwrap();
    assert_eq!(llm.provider.name, "glm");
    assert!(llm.source.contains("ZHIPU_API_KEY"));
    let llm = from_env(|name| (name == "deepseek").then(|| "k".to_string())).unwrap();
    assert_eq!(llm.provider.name, "deepseek");
    assert!(llm.source.contains("DEEPSEEK_API_KEY"));
    assert!(from_env(no_key).is_none());
    // 两家都有 key 时优先用 DeepSeek。
    let llm = from_env(|_| Some("k".to_string())).unwrap();
    assert_eq!(llm.provider.name, "deepseek");
    assert!(llm.source.contains("DEEPSEEK_API_KEY"));
}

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
