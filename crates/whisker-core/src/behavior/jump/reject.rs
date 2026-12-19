//! 跳跃请求结构化拒绝原因枚举 `JumpRejectReason` 及其错误码与中文提示。

use std::fmt;

/// 跳跃请求被拒绝的结构化原因（无堆分配，`Display` 保持既有中文提示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JumpRejectReason {
    Onboard,
    Departing,
    DoNotDisturb,
    PrivacyCover,
    PhysicalActive,
    SupportLost,
    NoTarget,
    NoArc,
    NoWindow,
    EnvelopeOut,
    HigherEnvelopeOut,
    AlreadyHighest,
}

impl JumpRejectReason {
    /// 全部拒绝原因枚举，供契约测试与序列化核对。
    pub const ALL: [Self; 12] = [
        Self::Onboard,
        Self::Departing,
        Self::DoNotDisturb,
        Self::PrivacyCover,
        Self::PhysicalActive,
        Self::SupportLost,
        Self::NoTarget,
        Self::NoArc,
        Self::NoWindow,
        Self::EnvelopeOut,
        Self::HigherEnvelopeOut,
        Self::AlreadyHighest,
    ];

    /// 稳定机器可读的 `snake_case` 拒绝码。
    pub const fn code(self) -> &'static str {
        match self {
            Self::Onboard => "onboard",
            Self::Departing => "departing",
            Self::DoNotDisturb => "do_not_disturb",
            Self::PrivacyCover => "privacy_cover",
            Self::PhysicalActive => "physical_active",
            Self::SupportLost => "support_lost",
            Self::NoTarget => "no_target",
            Self::NoArc => "no_arc",
            Self::NoWindow => "no_window",
            Self::EnvelopeOut => "envelope_out",
            Self::HigherEnvelopeOut => "higher_envelope_out",
            Self::AlreadyHighest => "already_highest",
        }
    }

    /// 面向用户与日志的中文拒绝原因。
    pub const fn message(self) -> &'static str {
        match self {
            Self::Onboard => "开箱流程中无法跳跃",
            Self::Departing => "退出演出期间无法跳跃",
            Self::DoNotDisturb => "免打扰模式已开启，无法跳跃",
            Self::PrivacyCover => "捂眼或密码框聚焦期间无法跳跃",
            Self::PhysicalActive => "当前处于物理强制态，无法发起跳跃",
            Self::SupportLost => "当前支撑面已失效，无法发起跳跃",
            Self::NoTarget => "当前没有可达的跳跃目标平台",
            Self::NoArc => "目标跳跃抛物线无合法解",
            Self::NoWindow => "当前没有可跳的窗口",
            Self::EnvelopeOut => "窗口超出跳跃范围",
            Self::HigherEnvelopeOut => "更高窗口超出跳跃范围",
            Self::AlreadyHighest => "当前已在最高窗口",
        }
    }
}

impl fmt::Display for JumpRejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for JumpRejectReason {}
