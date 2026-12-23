//! Phase 2 生物共振审计日志契约：统一 `target = "bio"` 事件枚举、紧凑键值格式化与最近记录环形缓冲。

use std::collections::VecDeque;
use std::fmt::Write as _;

/// 生物共振审计日志的统一 `target` 标识。
pub const BIO_LOG_TARGET: &str = "bio";

/// 调试面板遥测区保留的最近 `target = "bio"` 日志上限。
pub const MAX_RECENT_BIO_LOGS: usize = 10;

/// 生物共振审计日志级别（离散因果事件走 `Info`，连续演化汇总走 `Debug`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BioLogLevel {
    /// 离散因果事件，发生即记。
    Info,
    /// 连续演化周期汇总或瞬时脉冲记录。
    Debug,
}

impl BioLogLevel {
    /// 返回稳定英文小写级别键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

/// `target = "bio"` 稳定英文 `snake_case` 事件键名（遵守 i18n 零返工护栏）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BioAuditEvent {
    FeedEaten,
    FeedPartial,
    FeedRefusedFull,
    FeedRefusedSatiated,
    TrustDelta,
    OverstimulatedEnter,
    OverstimulatedExit,
    BellyTrustUnlocked,
    BodyConditionChanged,
    MoodToneChanged,
    AutoDrink,
    AutoEat,
    OfflineCatchup,
    HabitUpdate,
    CircadianUpdate,
    MetabolicDigest,
    AffectImpulse,
    DebugTuningOverride,
    DebugTuningReset,
    DebugStateWrite,
    DebugFastForward,
}

impl BioAuditEvent {
    /// 返回稳定的 `snake_case` 事件键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FeedEaten => "feed_eaten",
            Self::FeedPartial => "feed_partial",
            Self::FeedRefusedFull => "feed_refused_full",
            Self::FeedRefusedSatiated => "feed_refused_satiated",
            Self::TrustDelta => "trust_delta",
            Self::OverstimulatedEnter => "overstimulated_enter",
            Self::OverstimulatedExit => "overstimulated_exit",
            Self::BellyTrustUnlocked => "belly_trust_unlocked",
            Self::BodyConditionChanged => "body_condition_changed",
            Self::MoodToneChanged => "mood_tone_changed",
            Self::AutoDrink => "auto_drink",
            Self::AutoEat => "auto_eat",
            Self::OfflineCatchup => "offline_catchup",
            Self::HabitUpdate => "habit_update",
            Self::CircadianUpdate => "circadian_update",
            Self::MetabolicDigest => "metabolic_digest",
            Self::AffectImpulse => "affect_impulse",
            Self::DebugTuningOverride => "debug_tuning_override",
            Self::DebugTuningReset => "debug_tuning_reset",
            Self::DebugStateWrite => "debug_state_write",
            Self::DebugFastForward => "debug_fast_forward",
        }
    }

    /// 返回该事件对应的默认日志级别。
    pub const fn default_level(self) -> BioLogLevel {
        match self {
            Self::MetabolicDigest | Self::AffectImpulse => BioLogLevel::Debug,
            _ => BioLogLevel::Info,
        }
    }
}

/// 紧凑审计字段值：支持标量、前后变化量、当日额度比值与文本。
#[derive(Debug, Clone, PartialEq)]
pub enum BioAuditValue {
    /// 前后变化与增量，格式化为 `<before>-><after>(<+/-delta>)`。
    Delta {
        before: f32,
        after: f32,
        precision: u8,
    },
    /// 前后变化但不带增量括号，格式化为 `<before>-><after>`。
    Transition {
        before: f32,
        after: f32,
        precision: u8,
    },
    /// 额度比值，格式化为 `<used>/<cap>`。
    Ratio { used: f32, cap: f32, precision: u8 },
    /// 单个浮点数，格式化为固定小数位。
    Float { value: f32, precision: u8 },
    /// 布尔标记。
    Bool(bool),
    /// 稳定英文标识文本。
    Text(String),
}

impl BioAuditValue {
    fn write_compact(&self, out: &mut String) {
        match self {
            Self::Delta {
                before,
                after,
                precision,
            } => {
                let p = usize::from((*precision).min(4));
                let b = finite_or_zero(*before);
                let a = finite_or_zero(*after);
                let d = a - b;
                let _ = write!(out, "{b:.p$}->{a:.p$}({d:+.p$})");
            }
            Self::Transition {
                before,
                after,
                precision,
            } => {
                let p = usize::from((*precision).min(4));
                let b = finite_or_zero(*before);
                let a = finite_or_zero(*after);
                let _ = write!(out, "{b:.p$}->{a:.p$}");
            }
            Self::Ratio {
                used,
                cap,
                precision,
            } => {
                let p = usize::from((*precision).min(4));
                let u = finite_or_zero(*used);
                let c = finite_or_zero(*cap);
                let _ = write!(out, "{u:.p$}/{c:.p$}");
            }
            Self::Float { value, precision } => {
                let p = usize::from((*precision).min(4));
                let v = finite_or_zero(*value);
                let _ = write!(out, "{v:.p$}");
            }
            Self::Bool(v) => {
                let _ = write!(out, "{v}");
            }
            Self::Text(s) => {
                out.push_str(&sanitize_token(s));
            }
        }
    }
}

/// 单条紧凑审计键值项。
#[derive(Debug, Clone, PartialEq)]
pub struct BioAuditField {
    pub key: String,
    pub value: BioAuditValue,
}

impl BioAuditField {
    /// 构造带前后增量的浮点字段。
    pub fn delta(key: impl Into<String>, before: f32, after: f32, precision: u8) -> Self {
        Self {
            key: key.into(),
            value: BioAuditValue::Delta {
                before,
                after,
                precision,
            },
        }
    }

    /// 构造仅显示 `before->after` 的浮点字段。
    pub fn transition(key: impl Into<String>, before: f32, after: f32, precision: u8) -> Self {
        Self {
            key: key.into(),
            value: BioAuditValue::Transition {
                before,
                after,
                precision,
            },
        }
    }

    /// 构造 `used/cap` 额度比值字段。
    pub fn ratio(key: impl Into<String>, used: f32, cap: f32, precision: u8) -> Self {
        Self {
            key: key.into(),
            value: BioAuditValue::Ratio {
                used,
                cap,
                precision,
            },
        }
    }

    /// 构造单个浮点字段。
    pub fn float(key: impl Into<String>, value: f32, precision: u8) -> Self {
        Self {
            key: key.into(),
            value: BioAuditValue::Float { value, precision },
        }
    }

    /// 构造布尔字段。
    pub fn bool(key: impl Into<String>, value: bool) -> Self {
        Self {
            key: key.into(),
            value: BioAuditValue::Bool(value),
        }
    }

    /// 构造文本字段。
    pub fn text(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: BioAuditValue::Text(value.into()),
        }
    }
}

/// 一条结构化的 `target = "bio"` 审计日志记录。
#[derive(Debug, Clone, PartialEq)]
pub struct BioAuditEntry {
    pub level: BioLogLevel,
    pub event: BioAuditEvent,
    pub reason: String,
    pub fields: Vec<BioAuditField>,
}

impl BioAuditEntry {
    /// 使用事件默认级别构造审计记录。
    pub fn new(event: BioAuditEvent, reason: impl Into<String>) -> Self {
        Self {
            level: event.default_level(),
            event,
            reason: sanitize_token(&reason.into()),
            fields: Vec::new(),
        }
    }

    /// 链式追加一个紧凑键值字段。
    pub fn with_field(mut self, field: BioAuditField) -> Self {
        self.fields.push(field);
        self
    }

    /// 按 Phase 2 规范格式化为单行紧凑键值字符串：`event=<事件> reason=<原因> <k>=<v> ...`。
    pub fn format_line(&self) -> String {
        let reason = if self.reason.is_empty() {
            "unspecified".to_string()
        } else {
            sanitize_token(&self.reason)
        };
        let mut out = format!("event={} reason={reason}", self.event.as_str());
        for field in &self.fields {
            let key = sanitize_token(&field.key);
            if key.is_empty() {
                continue;
            }
            out.push(' ');
            out.push_str(&key);
            out.push('=');
            field.value.write_compact(&mut out);
        }
        out
    }
}

/// 调试面板遥测区使用的有界环形日志缓冲（默认保留最近 10 条）。
#[derive(Debug, Clone, PartialEq)]
pub struct BioAuditRing {
    capacity: usize,
    entries: VecDeque<BioAuditEntry>,
}

impl Default for BioAuditRing {
    fn default() -> Self {
        Self::with_capacity(MAX_RECENT_BIO_LOGS)
    }
}

impl BioAuditRing {
    /// 构造指定容量的有界缓冲（容量至少为 1）。
    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: VecDeque::with_capacity(cap),
        }
    }

    /// 写入一条审计日志，超出容量时自动淘汰最旧记录。
    pub fn push(&mut self, entry: BioAuditEntry) {
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// 清空全部缓冲记录。
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// 返回当前已缓存条数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 当前缓冲是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 返回按时间从旧到新排列的记录快照。
    pub fn snapshot(&self) -> Vec<BioAuditEntry> {
        self.entries.iter().cloned().collect()
    }

    /// 返回格式化后的紧凑文本行列表（从旧到新）。
    pub fn formatted_lines(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(BioAuditEntry::format_line)
            .collect()
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn sanitize_token(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|ch| if ch.is_whitespace() { '_' } else { ch })
        .collect()
}
