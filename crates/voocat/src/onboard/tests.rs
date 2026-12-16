//! 首次开箱纯逻辑的单元测试：名字与暗号校验、探活结果归类与配置进度往返。

use super::*;

fn scratch(tag: &str) -> AppDirs {
    let dir = std::env::temp_dir().join(format!("voocat-onboard-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    AppDirs { home: dir }
}

fn system_font() -> Option<Font> {
    Font::load_system().ok()
}

#[test]
fn a_name_is_trimmed_and_counted_by_visible_characters() {
    assert_eq!(check_name("  团子 \n", None).unwrap(), "团子");
    assert_eq!(
        check_name(&"字".repeat(MAX_NAME_CHARS), None)
            .unwrap()
            .len(),
        24
    );
    assert_eq!(
        check_name(&"字".repeat(MAX_NAME_CHARS + 1), None),
        Err(NameProblem::TooLong)
    );
    assert_eq!(
        check_name(&"e\u{301}".repeat(MAX_NAME_CHARS), None)
            .unwrap()
            .chars()
            .count(),
        16
    );
    assert_eq!(
        check_name(&"e\u{301}".repeat(MAX_NAME_CHARS + 1), None),
        Err(NameProblem::TooLong)
    );
}

#[test]
fn blank_and_control_characters_are_not_names() {
    assert_eq!(check_name("", None), Err(NameProblem::Empty));
    assert_eq!(check_name("  \t ", None), Err(NameProblem::Empty));
    assert_eq!(check_name("团\n子", None), Err(NameProblem::Control('\n')));
    assert_eq!(NameProblem::Empty.line(), None);
    assert_eq!(NameProblem::Control('\n').line(), None);
    assert_eq!(NameProblem::TooLong.line(), Some("铭牌刻不下了"));
}

#[test]
fn characters_the_font_cannot_draw_are_refused() {
    let Some(font) = system_font() else {
        return;
    };
    assert_eq!(check_name("团子", Some(&font)).unwrap(), "团子");
    assert_eq!(check_name("Xu Mao", Some(&font)).unwrap(), "Xu Mao");
    assert_eq!(
        check_name("🐱", Some(&font)),
        Err(NameProblem::Unprintable('🐱'))
    );
    assert_eq!(
        NameProblem::Unprintable('🐱').line(),
        Some("这个字刻不出来")
    );
    assert_eq!(check_name("🐱", None).unwrap(), "🐱");
}

#[test]
fn a_key_is_trimmed_and_must_not_hide_whitespace_inside() {
    assert_eq!(check_key("  sk-abc\n").unwrap(), "sk-abc");
    assert_eq!(check_key("   "), Err(KeyProblem::Empty));
    assert_eq!(check_key("sk-abc def"), Err(KeyProblem::Malformed));
    assert_eq!(check_key("sk-abc\ndef"), Err(KeyProblem::Malformed));
    assert_eq!(check_key("sk-abc\u{7F}"), Err(KeyProblem::Malformed));
    assert_eq!(
        check_key(&"k".repeat(MAX_KEY_CHARS)).unwrap().len(),
        MAX_KEY_CHARS
    );
    assert_eq!(
        check_key(&"k".repeat(MAX_KEY_CHARS + 1)),
        Err(KeyProblem::TooLong)
    );
    assert_eq!(KeyProblem::Empty.line(), "暗号呢？");
    assert_eq!(KeyProblem::Malformed.line(), "暗号里有怪东西，重新粘一次");
}

#[test]
fn call_validation_and_ping_outcomes_match_spec() {
    let empty = Call {
        planet: Planet::Glm,
        key: " ".into(),
        base_url: String::new(),
        model: String::new(),
    };
    assert_eq!(empty.to_provider().unwrap_err(), "暗号呢？");

    let bad_url = Call {
        planet: Planet::Custom,
        key: "sk-1".into(),
        base_url: "example.com".into(),
        model: "m".into(),
    };
    assert_eq!(bad_url.to_provider().unwrap_err(), "这个地址飞不到喵星");

    let no_model = Call {
        planet: Planet::Custom,
        key: "sk-1".into(),
        base_url: "http://127.0.0.1:8000/v1".into(),
        model: "  ".into(),
    };
    assert_eq!(
        no_model.to_provider().unwrap_err(),
        "喵星有很多个，要说找哪一个"
    );

    assert_eq!(
        evaluate_ping(Ok(()), "小橘"),
        CallOutcome::Passed {
            line: "喵星说：欢迎回家，小橘！".into()
        }
    );
    assert_eq!(
        evaluate_ping(Err(&LlmError::Status(429, String::new())), "小橘"),
        CallOutcome::AskKeep {
            line: "喵星电话卡欠费了"
        }
    );
    assert_eq!(
        evaluate_ping(Err(&LlmError::Status(401, String::new())), "小橘"),
        CallOutcome::Failed {
            line: "喵星不认这个暗号，key 再看看"
        }
    );
    assert_eq!(
        evaluate_ping(Err(&LlmError::Transport("timeout".into())), "小橘"),
        CallOutcome::Failed {
            line: "呼叫发不出去，看看网络和地址"
        }
    );
    assert_eq!(
        evaluate_ping(Err(&LlmError::Stream("empty".into())), "小橘"),
        CallOutcome::Failed {
            line: "接通了但对面不说话，模型名再看看"
        }
    );
}

#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct PersonaFile {
    name: Option<String>,
    traits: Option<String>,
}

fn read_persona(dirs: &AppDirs) -> PersonaFile {
    let text = std::fs::read_to_string(dirs.config_dir().join("persona.toml")).unwrap();
    toml::from_str(&text).expect("写出来的人设文件要能读回去")
}

#[test]
fn saving_a_name_and_llm_and_progress_round_trip() {
    let dirs = scratch("roundtrip");
    save_name(&dirs, "咪咪").unwrap();
    assert_eq!(read_persona(&dirs).name.as_deref(), Some("咪咪"));

    let call = Call {
        planet: Planet::Custom,
        key: "sk-test".into(),
        base_url: "http://127.0.0.1:8000/v1/".into(),
        model: "local-model".into(),
    };
    save_llm(&dirs, &call).unwrap();
    let loaded = crate::llm_config::load(&dirs).unwrap().expect("应当启用");
    assert_eq!(loaded.provider.name, "custom");
    assert_eq!(loaded.provider.base_url, "http://127.0.0.1:8000/v1");
    assert_eq!(loaded.provider.model, "local-model");
    assert_eq!(loaded.provider.api_key, "sk-test");

    let p = Progress {
        calmed: true,
        named: true,
        called: false,
        done: false,
    };
    p.save(&dirs).unwrap();
    assert_eq!(Progress::load(&dirs), p);

    // 预设星球填写模型名时覆盖默认模型；留空时保持默认且不写入 model 字段。
    let ds_custom = Call {
        planet: Planet::DeepSeek,
        key: "sk-ds".into(),
        base_url: String::new(),
        model: " deepseek-reasoner ".into(),
    };
    assert_eq!(ds_custom.to_provider().unwrap().model, "deepseek-reasoner");
    save_llm(&dirs, &ds_custom).unwrap();
    let loaded_ds = crate::llm_config::load(&dirs).unwrap().unwrap();
    assert_eq!(loaded_ds.provider.name, "deepseek");
    assert_eq!(loaded_ds.provider.model, "deepseek-reasoner");

    let glm_default = Call {
        planet: Planet::Glm,
        key: "sk-glm".into(),
        base_url: String::new(),
        model: "  ".into(),
    };
    assert_eq!(
        glm_default.to_provider().unwrap().model,
        whisker_llm::provider::GLM_DEFAULT_MODEL
    );
    save_llm(&dirs, &glm_default).unwrap();
    let raw_glm = crate::llm_config::load_raw(&dirs).unwrap();
    assert_eq!(raw_glm.provider, "glm");
    assert_eq!(raw_glm.model, None);

    let _ = std::fs::remove_dir_all(&dirs.home);
}
