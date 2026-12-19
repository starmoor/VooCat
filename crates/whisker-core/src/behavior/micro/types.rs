//! 过程微动作核心类型、枚举标识、三段包络、只读规格与活跃槽位定义。

use crate::{
    stats::{Needs, Personality},
    time::MonoMs,
};

use super::super::{
    Behavior,
    micro_specs::SPECS,
    spec::{AmbientPolicy, BehaviorMask, ChannelMask},
    state::SpeechCue,
};

/// 内置微动作总数，与 `MicroId::index()` 一一对应。
pub const MICRO_COUNT: usize = 27;
/// 微动作槽位组数（`Detail` 与 `Expressive`）。
pub const MICRO_GROUP_COUNT: usize = 2;

/// 内置 27 个过程微动作标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MicroId {
    EarTwitch,
    ScruffStruggle,
    HeldCurl,
    Sneeze,
    Stumble,
    TailGlance,
    DreamKick,
    KeyboardMash,
    GroomPause,
    LedgeDangle,
    HeadTilt,
    SlowBlink,
    PawShake,
    EarFlatten,
    TailWrap,
    NoseLick,
    BackRipple,
    LoafTuck,
    WhiskerSplay,
    ChirpChatter,
    CheekRub,
    TailTipFlick,
    EarSwivel,
    PawTuckShift,
    ChinStretch,
    NoseTwitch,
    ShoulderRoll,
}

impl MicroId {
    /// 全部内置微动作按固定下标顺序排列。
    pub const ALL: [MicroId; MICRO_COUNT] = [
        MicroId::EarTwitch,
        MicroId::ScruffStruggle,
        MicroId::HeldCurl,
        MicroId::Sneeze,
        MicroId::Stumble,
        MicroId::TailGlance,
        MicroId::DreamKick,
        MicroId::KeyboardMash,
        MicroId::GroomPause,
        MicroId::LedgeDangle,
        MicroId::HeadTilt,
        MicroId::SlowBlink,
        MicroId::PawShake,
        MicroId::EarFlatten,
        MicroId::TailWrap,
        MicroId::NoseLick,
        MicroId::BackRipple,
        MicroId::LoafTuck,
        MicroId::WhiskerSplay,
        MicroId::ChirpChatter,
        MicroId::CheekRub,
        MicroId::TailTipFlick,
        MicroId::EarSwivel,
        MicroId::PawTuckShift,
        MicroId::ChinStretch,
        MicroId::NoseTwitch,
        MicroId::ShoulderRoll,
    ];

    /// 紧凑数组下标。
    pub const fn index(self) -> usize {
        match self {
            MicroId::EarTwitch => 0,
            MicroId::ScruffStruggle => 1,
            MicroId::HeldCurl => 2,
            MicroId::Sneeze => 3,
            MicroId::Stumble => 4,
            MicroId::TailGlance => 5,
            MicroId::DreamKick => 6,
            MicroId::KeyboardMash => 7,
            MicroId::GroomPause => 8,
            MicroId::LedgeDangle => 9,
            MicroId::HeadTilt => 10,
            MicroId::SlowBlink => 11,
            MicroId::PawShake => 12,
            MicroId::EarFlatten => 13,
            MicroId::TailWrap => 14,
            MicroId::NoseLick => 15,
            MicroId::BackRipple => 16,
            MicroId::LoafTuck => 17,
            MicroId::WhiskerSplay => 18,
            MicroId::ChirpChatter => 19,
            MicroId::CheekRub => 20,
            MicroId::TailTipFlick => 21,
            MicroId::EarSwivel => 22,
            MicroId::PawTuckShift => 23,
            MicroId::ChinStretch => 24,
            MicroId::NoseTwitch => 25,
            MicroId::ShoulderRoll => 26,
        }
    }

    /// 静态规格元数据。
    pub const fn spec(self) -> &'static MicroSpec {
        &SPECS[self.index()]
    }

    /// CLI 与控制协议使用的稳定蛇形标识（与 `docs/ACTION_SYSTEM.md` 一致）。
    pub const fn as_str(self) -> &'static str {
        match self {
            MicroId::EarTwitch => "ear_twitch",
            MicroId::ScruffStruggle => "scruff_struggle",
            MicroId::HeldCurl => "held_curl",
            MicroId::Sneeze => "sneeze",
            MicroId::Stumble => "stumble",
            MicroId::TailGlance => "tail_glance",
            MicroId::DreamKick => "dream_kick",
            MicroId::KeyboardMash => "keyboard_mash",
            MicroId::GroomPause => "groom_pause",
            MicroId::LedgeDangle => "ledge_dangle",
            MicroId::HeadTilt => "head_tilt",
            MicroId::SlowBlink => "slow_blink",
            MicroId::PawShake => "paw_shake",
            MicroId::EarFlatten => "ear_flatten",
            MicroId::TailWrap => "tail_wrap",
            MicroId::NoseLick => "nose_lick",
            MicroId::BackRipple => "back_ripple",
            MicroId::LoafTuck => "loaf_tuck",
            MicroId::WhiskerSplay => "whisker_splay",
            MicroId::ChirpChatter => "chirp_chatter",
            MicroId::CheekRub => "cheek_rub",
            MicroId::TailTipFlick => "tail_tip_flick",
            MicroId::EarSwivel => "ear_swivel",
            MicroId::PawTuckShift => "paw_tuck_shift",
            MicroId::ChinStretch => "chin_stretch",
            MicroId::NoseTwitch => "nose_twitch",
            MicroId::ShoulderRoll => "shoulder_roll",
        }
    }

    /// 按稳定标识解析微动作枚举（兼容大小写与连字符）。
    pub fn parse(raw: &str) -> Option<Self> {
        let key = raw.trim().to_ascii_lowercase().replace('-', "_");
        Self::ALL.into_iter().find(|id| id.as_str() == key)
    }
}

/// 微动作槽位分组：轻细节与显著插曲互不抢占。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicroGroup {
    Detail,
    Expressive,
}

impl MicroGroup {
    pub const fn index(self) -> usize {
        match self {
            MicroGroup::Detail => 0,
            MicroGroup::Expressive => 1,
        }
    }
}

/// 微动作与主动作姿态的混合方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    /// 在主动作姿态上叠加偏移。
    Additive,
    /// 覆写所占通道；若与宿主 `busy_channels` 重叠则跳过。
    Override,
}

/// 三段线性包络（毫秒）：`attack` 升至 1、`hold` 保持 1、`release` 降至 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Envelope {
    pub attack_ms: u32,
    pub hold_ms: u32,
    pub release_ms: u32,
}

impl Envelope {
    pub const fn total_ms(self) -> u64 {
        (self.attack_ms as u64)
            .saturating_add(self.hold_ms as u64)
            .saturating_add(self.release_ms as u64)
    }

    pub fn weight(self, elapsed_ms: u64) -> f32 {
        let a = self.attack_ms as u64;
        let h = self.hold_ms as u64;
        let r = self.release_ms as u64;
        if elapsed_ms < a {
            if a == 0 {
                1.0
            } else {
                (elapsed_ms as f32 / a as f32).clamp(0.0, 1.0)
            }
        } else if elapsed_ms < a.saturating_add(h) {
            1.0
        } else {
            let tail = elapsed_ms.saturating_sub(a.saturating_add(h));
            if r == 0 || tail >= r {
                0.0
            } else {
                (1.0 - tail as f32 / r as f32).clamp(0.0, 1.0)
            }
        }
    }
}

/// 单个微动作的静态只读规格。
#[derive(Debug, Clone, Copy)]
pub struct MicroSpec {
    pub id: MicroId,
    pub group: MicroGroup,
    pub hosts: BehaviorMask,
    pub min_host_elapsed_ms: u64,
    pub channels: ChannelMask,
    pub base_rate_per_sec: f32,
    pub cooldown_ms: u64,
    pub envelope: Envelope,
    pub blend: BlendMode,
    pub speech: Option<SpeechCue>,
    pub allow_in_quiet: bool,
}

/// 单个槽位内正在播放的微动作实例。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveMicro {
    pub id: MicroId,
    pub elapsed_ms: u64,
    pub variant: u8,
}

impl ActiveMicro {
    pub fn weight(self) -> f32 {
        self.id.spec().envelope.weight(self.elapsed_ms)
    }

    pub fn is_finished(self) -> bool {
        self.elapsed_ms >= self.id.spec().envelope.total_ms()
    }
}

/// 推进微动作所需的只读上下文。
pub(in super::super) struct MicroContext<'a> {
    pub host: Behavior,
    pub host_elapsed_ms: u64,
    pub now: MonoMs,
    pub dt_ms: u64,
    pub policy: AmbientPolicy,
    pub personality: &'a Personality,
    pub needs: &'a Needs,
    pub age_months: f32,
    pub activity: f32,
    pub recent_pet_60s: bool,
    pub near_window_ledge: bool,
    pub affect: crate::affect::Affect,
}

/// 单拍推进后新触发的微动作结果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in super::super) struct MicroTick {
    pub triggered_detail: Option<MicroId>,
    pub triggered_expressive: Option<MicroId>,
}
