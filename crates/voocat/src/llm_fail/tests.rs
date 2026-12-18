//! 大模型失败分类、播报频率与恢复提示纯逻辑单元测试。

use super::*;

#[test]
fn every_llm_error_maps_to_the_onboarding_table() {
    let cases = [
        (
            LlmError::Transport("timeout".into()),
            CallFailure::Transport,
            "呼叫发不出去，看看网络和地址",
        ),
        (
            LlmError::Status(401, "invalid key".into()),
            CallFailure::Unauthorized,
            "喵星不认这个暗号，key 再看看",
        ),
        (
            LlmError::Status(403, "forbidden".into()),
            CallFailure::Unauthorized,
            "喵星不认这个暗号，key 再看看",
        ),
        (
            LlmError::Status(402, "insufficient balance".into()),
            CallFailure::QuotaOrRateLimit,
            "喵星电话卡欠费了",
        ),
        (
            LlmError::Status(429, "rate limit".into()),
            CallFailure::QuotaOrRateLimit,
            "喵星电话卡欠费了",
        ),
        (
            LlmError::Status(404, "not found".into()),
            CallFailure::NotFound,
            "这个地址上没有星球，地址和模型名再看看",
        ),
        (
            LlmError::Status(400, "bad request".into()),
            CallFailure::ServerError,
            "喵星回了个怪声音",
        ),
        (
            LlmError::Status(503, "unavailable".into()),
            CallFailure::ServerError,
            "喵星回了个怪声音",
        ),
        (
            LlmError::Invalid("bad url".into()),
            CallFailure::BadUrl,
            "这个地址飞不到喵星",
        ),
        (
            LlmError::Stream("empty".into()),
            CallFailure::EmptyStream,
            "接通了但对面不说话，模型名再看看",
        ),
    ];
    for (err, expected_kind, expected_line) in cases {
        let kind = CallFailure::from_error(&err);
        assert_eq!(kind, expected_kind, "{err}");
        assert_eq!(kind.line(), expected_line, "{err}");
    }
    assert_eq!(CallFailure::EmptyKey.line(), "暗号呢？");
    assert_eq!(
        CallFailure::MissingModel.line(),
        "喵星有很多个，要说找哪一个"
    );
    assert!(CallFailure::QuotaOrRateLimit.can_keep_anyway());
    assert!(!CallFailure::Unauthorized.can_keep_anyway());
}

#[test]
fn config_errors_are_announced_once_per_run() {
    let mut r = FailureReporter::default();
    for kind in [
        CallFailure::Unauthorized,
        CallFailure::BadUrl,
        CallFailure::NotFound,
    ] {
        assert_eq!(r.on_react_failure(kind, MonoMs(0)), Some(kind.line()));
        assert_eq!(r.on_react_failure(kind, MonoMs(1000)), None);
        // 过了两小时还是不重复说，要人改配置才行。
        assert_eq!(
            r.on_react_failure(kind, MonoMs(TRANSIENT_COOLDOWN_MS * 2)),
            None
        );
    }
}

#[test]
fn transient_errors_repeat_at_most_once_per_hour() {
    let mut r = FailureReporter::default();
    // 零时刻也要正常说第一次，不能把 0 当成“没说过”的哨兵值。
    assert_eq!(
        r.on_react_failure(CallFailure::QuotaOrRateLimit, MonoMs(0)),
        Some("喵星电话卡欠费了")
    );
    assert_eq!(
        r.on_react_failure(
            CallFailure::QuotaOrRateLimit,
            MonoMs(TRANSIENT_COOLDOWN_MS - 1)
        ),
        None
    );
    // 满一小时后允许再说一次。
    assert_eq!(
        r.on_react_failure(CallFailure::QuotaOrRateLimit, MonoMs(TRANSIENT_COOLDOWN_MS)),
        Some("喵星电话卡欠费了")
    );
    assert_eq!(
        r.on_react_failure(
            CallFailure::QuotaOrRateLimit,
            MonoMs(TRANSIENT_COOLDOWN_MS + 10_000)
        ),
        None
    );
    // 换一种临时错误不受另一种的冷却牵连。
    assert_eq!(
        r.on_react_failure(
            CallFailure::Transport,
            MonoMs(TRANSIENT_COOLDOWN_MS + 10_000)
        ),
        Some("呼叫发不出去，看看网络和地址")
    );
}

#[test]
fn recovery_speaks_once_after_announced_failure_and_keeps_cooldown() {
    let mut r = FailureReporter::default();
    // 从没失败过，成功时不额外说话。
    assert!(!r.needs_recovery());
    assert_eq!(r.on_success(), None);

    assert_eq!(
        r.on_react_failure(CallFailure::QuotaOrRateLimit, MonoMs(1000)),
        Some("喵星电话卡欠费了")
    );
    assert!(r.needs_recovery());
    let recovered = r.on_success().expect("说过失败后第一次成功要报接通");
    assert!(recovered.contains("接通了"), "{recovered}");
    // 第二次成功不再重复报接通。
    assert!(!r.needs_recovery());
    assert_eq!(r.on_success(), None);
    // 抖动场景：恢复后不到一小时又遇同种临时错，仍受一小时冷却约束，不交替刷屏。
    assert_eq!(
        r.on_react_failure(CallFailure::QuotaOrRateLimit, MonoMs(2000)),
        None
    );
    assert!(!r.needs_recovery());
    // 满一小时后允许再次播报。
    assert_eq!(
        r.on_react_failure(
            CallFailure::QuotaOrRateLimit,
            MonoMs(1000 + TRANSIENT_COOLDOWN_MS)
        ),
        Some("喵星电话卡欠费了")
    );
}

#[test]
fn chat_failure_always_speaks_and_triggers_recovery_later() {
    let mut r = FailureReporter::default();
    assert_eq!(
        r.on_chat_failure(CallFailure::Unauthorized, MonoMs(100)),
        "喵星不认这个暗号，key 再看看"
    );
    // 主人又来聊，照样答具体原因，不沉默。
    assert_eq!(
        r.on_chat_failure(CallFailure::Unauthorized, MonoMs(200)),
        "喵星不认这个暗号，key 再看看"
    );
    // 但随后的反应失败已经报过了，不重复打扰。
    assert_eq!(
        r.on_react_failure(CallFailure::Unauthorized, MonoMs(300)),
        None
    );
    // 修好之后第一次成功，报接通。
    assert!(r.on_success().is_some());
}

#[test]
fn config_io_error_classification() {
    let url_err = io::Error::new(
        io::ErrorKind::InvalidInput,
        "base_url 要以 http:// 或 https:// 开头：example.com",
    );
    assert_eq!(
        CallFailure::from_config_error(&url_err),
        Some(CallFailure::BadUrl)
    );
    let key_err = io::Error::new(
        io::ErrorKind::NotFound,
        "llm.toml 没给 api_key，环境变量 ZHIPU_API_KEY 也没有",
    );
    assert_eq!(
        CallFailure::from_config_error(&key_err),
        Some(CallFailure::EmptyKey)
    );
    let other = io::Error::new(io::ErrorKind::InvalidData, "llm.toml 读不出来：语法错");
    assert_eq!(CallFailure::from_config_error(&other), None);
}
