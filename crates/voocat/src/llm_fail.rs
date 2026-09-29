//! 大模型失败时的基础回应：把错误归类成与开箱第四幕共用的猫的话，并控制播报频率与恢复提示。
//! 话术表以此处为唯一定义，供运行中实例使用，并预留给开箱第四幕共用（开箱尚未接入）。

use std::io;

use whisker_core::time::MonoMs;
use whisker_llm::client::LlmError;

/// 可能自己好的错误，第一次说过之后隔这么久才允许再说一次。
pub const TRANSIENT_COOLDOWN_MS: u64 = 3_600_000;
/// 失败提示与恢复提示在气泡里至少停留的时长。
pub const FAILURE_SPEECH_MS: u64 = 5000;
/// 说过失败之后第一次成功时，猫说的接通提示。
pub const RECOVERY_LINE: &str = "和喵星重新接通了！";

/// 与 `docs/ONBOARDING.md` 第四幕「呼叫的结果」一一对应的失败类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallFailure {
    /// 暗号是空的，本地校验用。
    EmptyKey,
    /// 地址写得不对，本地 `parse_base_url` 或 `LlmError::Invalid`。
    BadUrl,
    /// 自定义服务商没填模型，开箱第四幕本地校验用。
    #[allow(dead_code)]
    MissingModel,
    /// 连不上或超时，`LlmError::Transport`。
    Transport,
    /// 401、403，暗号不对。
    Unauthorized,
    /// 402、429，欠费或限流。
    QuotaOrRateLimit,
    /// 404，地址上没有对应的接口或模型。
    NotFound,
    /// 其它 4xx、5xx，服务端出错。
    ServerError,
    /// 通了但流里没有可用内容，`LlmError::Stream`。
    EmptyStream,
}

/// 同一类失败在运行中的播报节奏。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    /// 要人改配置的错误：每次启动只说一次，之后只记日志。
    OncePerRun,
    /// 可能自己好的错误：第一次说，之后一小时最多再说一次。
    Hourly,
}

impl CallFailure {
    /// 把客户端返回的错误归到结果表里的某一行。
    pub fn from_error(err: &LlmError) -> CallFailure {
        match err {
            LlmError::Transport(_) => CallFailure::Transport,
            LlmError::Status(401 | 403, _) => CallFailure::Unauthorized,
            LlmError::Status(402 | 429, _) => CallFailure::QuotaOrRateLimit,
            LlmError::Status(404, _) => CallFailure::NotFound,
            LlmError::Status(_, _) => CallFailure::ServerError,
            LlmError::Invalid(_) => CallFailure::BadUrl,
            LlmError::Stream(_) => CallFailure::EmptyStream,
        }
    }

    /// 把启动读配置时的 `io::Error` 归到结果表里能对得上的那一行；语法错等对不上的返回 None。
    pub fn from_config_error(err: &io::Error) -> Option<CallFailure> {
        let msg = err.to_string();
        if msg.contains("base_url ") {
            return Some(CallFailure::BadUrl);
        }
        if err.kind() == io::ErrorKind::NotFound && msg.contains("api_key") {
            return Some(CallFailure::EmptyKey);
        }
        None
    }

    /// 猫说的话，与 `docs/ONBOARDING.md` 第四幕结果表保持唯一出处。
    pub const fn line(self) -> &'static str {
        match self {
            CallFailure::EmptyKey => "暗号呢？",
            CallFailure::BadUrl => "这个地址飞不到喵星",
            CallFailure::MissingModel => "喵星有很多个，要说找哪一个",
            CallFailure::Transport => "呼叫发不出去，看看网络和地址",
            CallFailure::Unauthorized => "喵星不认这个暗号，key 再看看",
            CallFailure::QuotaOrRateLimit => "喵星电话卡欠费了",
            CallFailure::NotFound => "这个地址上没有星球，地址和模型名再看看",
            CallFailure::ServerError => "喵星回了个怪声音",
            CallFailure::EmptyStream => "接通了但对面不说话，模型名再看看",
        }
    }

    /// 这类失败在运行中按什么节奏说。
    pub const fn cadence(self) -> Cadence {
        match self {
            CallFailure::EmptyKey
            | CallFailure::BadUrl
            | CallFailure::MissingModel
            | CallFailure::Unauthorized
            | CallFailure::NotFound => Cadence::OncePerRun,
            CallFailure::QuotaOrRateLimit
            | CallFailure::Transport
            | CallFailure::ServerError
            | CallFailure::EmptyStream => Cadence::Hourly,
        }
    }

    /// 开箱第四幕里是否允许用户选「先留着」把配置写下来。
    #[allow(dead_code)]
    pub const fn can_keep_anyway(self) -> bool {
        matches!(self, CallFailure::QuotaOrRateLimit)
    }
}

/// 跟踪一次运行期间说过哪些失败，控制频率与恢复后的接通提示。
#[derive(Debug, Default)]
pub struct FailureReporter {
    /// 上一次恢复或启动以来，是否已经对主人说过至少一次失败。
    announced_any: bool,
    /// 本次启动已经说过的配置类错误。
    once_said: Vec<CallFailure>,
    /// 各类临时错误上次播报的单调时刻。
    hourly_last: Vec<(CallFailure, MonoMs)>,
}

impl FailureReporter {
    /// 反应失败时现在应不应该说出来。不修改状态，方便调用方先检查气泡是否空闲。
    pub fn should_announce_react(&self, kind: CallFailure, now: MonoMs) -> bool {
        match kind.cadence() {
            Cadence::OncePerRun => !self.once_said.contains(&kind),
            Cadence::Hourly => self
                .hourly_last
                .iter()
                .find(|(k, _)| *k == kind)
                .is_none_or(|(_, at)| now.0.saturating_sub(at.0) >= TRANSIENT_COOLDOWN_MS),
        }
    }

    /// 记下这次失败已经对主人说过。
    pub fn mark_announced(&mut self, kind: CallFailure, now: MonoMs) {
        self.announced_any = true;
        match kind.cadence() {
            Cadence::OncePerRun => {
                if !self.once_said.contains(&kind) {
                    self.once_said.push(kind);
                }
            }
            Cadence::Hourly => {
                if let Some((_, at)) = self.hourly_last.iter_mut().find(|(k, _)| *k == kind) {
                    *at = now;
                } else {
                    self.hourly_last.push((kind, now));
                }
            }
        }
    }

    /// 反应失败：能说就记下并返回对应的话，不能说返回 None。
    pub fn on_react_failure(&mut self, kind: CallFailure, now: MonoMs) -> Option<&'static str> {
        if !self.should_announce_react(kind, now) {
            return None;
        }
        self.mark_announced(kind, now);
        Some(kind.line())
    }

    /// 聊天失败：主人正在等回话，一律按结果表说出来，同时更新播报记录。
    pub fn on_chat_failure(&mut self, kind: CallFailure, now: MonoMs) -> &'static str {
        self.mark_announced(kind, now);
        kind.line()
    }

    /// 当前是否正等着在下次成功时说一句接通了。只读，方便调用方先检查气泡再决定消费。
    pub fn needs_recovery(&self) -> bool {
        self.announced_any
    }

    /// 一次请求成功：如果此前说过失败，交出接通提示并清除待恢复标记；
    /// 不清空每小时冷却与本次启动单次记录，避免限流或网络抖动时失败与接通交替刷屏。
    pub fn on_success(&mut self) -> Option<&'static str> {
        if !self.announced_any {
            return None;
        }
        self.announced_any = false;
        Some(RECOVERY_LINE)
    }
}

#[cfg(test)]
mod tests {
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
}
