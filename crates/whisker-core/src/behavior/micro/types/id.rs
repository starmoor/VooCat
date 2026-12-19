//! 过程微动作标识 `MicroId` 的固定顺序表、下标映射、规格查找与协议标识解析。

use super::super::super::micro_specs::SPECS;
use super::{MICRO_COUNT, MicroId, MicroSpec};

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
