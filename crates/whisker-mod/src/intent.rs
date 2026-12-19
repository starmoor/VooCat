//! 意图：mod 想让猫做的事。运行时把它们翻成内核的 Event，mod 自己碰不到内核。

/// 猫会做的动作，与内核放行的短动作一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Stretch,
    Pounce,
    Drink,
    Eat,
}

impl Action {
    pub fn parse(text: &str) -> Option<Action> {
        match text {
            "stretch" => Some(Action::Stretch),
            "pounce" => Some(Action::Pounce),
            "drink" => Some(Action::Drink),
            "eat" => Some(Action::Eat),
            _ => None,
        }
    }
}

/// mod 侧可选的三档气泡交互模式，与内核 `SpeechKind` 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechKindTag {
    #[default]
    Passive,
    Interactive,
    Ack,
}

impl SpeechKindTag {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "passive" => Some(Self::Passive),
            "interactive" => Some(Self::Interactive),
            "ack" | "ack-required" | "ack_required" => Some(Self::Ack),
            _ => None,
        }
    }
}

/// 允许 mod 通过 `voocat.micro(id)` 触发的微动作白名单（与 `whisker_core::behavior::MicroId` 一致）。
pub const VALID_MICRO_IDS: &[&str] = &[
    "ear_twitch",
    "scruff_struggle",
    "held_curl",
    "sneeze",
    "stumble",
    "tail_glance",
    "dream_kick",
    "keyboard_mash",
    "groom_pause",
    "ledge_dangle",
    "head_tilt",
    "slow_blink",
    "paw_shake",
    "ear_flatten",
    "tail_wrap",
    "nose_lick",
    "back_ripple",
    "loaf_tuck",
    "whisker_splay",
    "chirp_chatter",
    "cheek_rub",
    "tail_tip_flick",
    "ear_swivel",
    "paw_tuck_shift",
    "chin_stretch",
    "nose_twitch",
    "shoulder_roll",
];

/// 校验并归一化微动作名（兼容大小写与连字符）。
pub fn normalize_micro_id(raw: &str) -> Option<&'static str> {
    let key = raw.trim().to_ascii_lowercase().replace('-', "_");
    VALID_MICRO_IDS.iter().copied().find(|&id| id == key)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// 说一句话（默认普通气泡）。截断与时长由内核定。
    Say {
        text: String,
    },
    /// 以指定交互档位说一句话（`passive` / `interactive` / `ack`）。
    SayWithKind {
        text: String,
        kind: SpeechKindTag,
    },
    Act {
        action: Action,
    },
    /// 触发白名单内的单个微动作。
    Micro {
        id: String,
    },
    /// 加一条定时提醒。时间是从零点起的秒数，`from` 与 `to` 要么都有要么都没有。
    SetReminder {
        text: String,
        every_minutes: u64,
        from: Option<u32>,
        to: Option<u32>,
    },
    /// 记下关于主人的一件事。
    Remember {
        note: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn valid_micro_ids_includes_slow_blink_and_normalizes_all() {
        assert_eq!(VALID_MICRO_IDS.len(), 27);
        let unique: HashSet<&str> = VALID_MICRO_IDS.iter().copied().collect();
        assert_eq!(
            unique.len(),
            VALID_MICRO_IDS.len(),
            "微动作白名单存在重复项"
        );
        assert!(VALID_MICRO_IDS.contains(&"slow_blink"));
        assert!(VALID_MICRO_IDS.contains(&"paw_shake"));
        assert!(VALID_MICRO_IDS.contains(&"ear_flatten"));
        assert!(VALID_MICRO_IDS.contains(&"tail_wrap"));
        assert!(VALID_MICRO_IDS.contains(&"nose_lick"));
        assert!(VALID_MICRO_IDS.contains(&"back_ripple"));
        assert!(VALID_MICRO_IDS.contains(&"loaf_tuck"));
        assert!(VALID_MICRO_IDS.contains(&"whisker_splay"));
        assert!(VALID_MICRO_IDS.contains(&"chirp_chatter"));
        assert!(VALID_MICRO_IDS.contains(&"cheek_rub"));
        assert!(VALID_MICRO_IDS.contains(&"tail_tip_flick"));
        assert!(VALID_MICRO_IDS.contains(&"ear_swivel"));
        assert!(VALID_MICRO_IDS.contains(&"paw_tuck_shift"));
        assert!(VALID_MICRO_IDS.contains(&"chin_stretch"));
        assert!(VALID_MICRO_IDS.contains(&"nose_twitch"));
        assert!(VALID_MICRO_IDS.contains(&"shoulder_roll"));
        for &id in VALID_MICRO_IDS {
            assert_eq!(normalize_micro_id(id), Some(id));
            let hyphen = id.replace('_', "-").to_ascii_uppercase();
            assert_eq!(normalize_micro_id(&format!("  {hyphen} ")), Some(id));
        }
        assert_eq!(normalize_micro_id("slow_blink"), Some("slow_blink"));
        assert_eq!(normalize_micro_id("slow-blink"), Some("slow_blink"));
        assert_eq!(normalize_micro_id(" SLOW_BLINK "), Some("slow_blink"));
        assert_eq!(normalize_micro_id("paw_shake"), Some("paw_shake"));
        assert_eq!(normalize_micro_id("paw-shake"), Some("paw_shake"));
        assert_eq!(normalize_micro_id(" PAW_SHAKE "), Some("paw_shake"));
        assert_eq!(normalize_micro_id("ear_flatten"), Some("ear_flatten"));
        assert_eq!(normalize_micro_id("ear-flatten"), Some("ear_flatten"));
        assert_eq!(normalize_micro_id(" EAR_FLATTEN "), Some("ear_flatten"));
        assert_eq!(normalize_micro_id("tail_wrap"), Some("tail_wrap"));
        assert_eq!(normalize_micro_id("tail-wrap"), Some("tail_wrap"));
        assert_eq!(normalize_micro_id(" TAIL_WRAP "), Some("tail_wrap"));
        assert_eq!(normalize_micro_id("nose_lick"), Some("nose_lick"));
        assert_eq!(normalize_micro_id("nose-lick"), Some("nose_lick"));
        assert_eq!(normalize_micro_id(" NOSE_LICK "), Some("nose_lick"));
        assert_eq!(normalize_micro_id("back_ripple"), Some("back_ripple"));
        assert_eq!(normalize_micro_id("back-ripple"), Some("back_ripple"));
        assert_eq!(normalize_micro_id(" BACK_RIPPLE "), Some("back_ripple"));
        assert_eq!(normalize_micro_id("loaf_tuck"), Some("loaf_tuck"));
        assert_eq!(normalize_micro_id("loaf-tuck"), Some("loaf_tuck"));
        assert_eq!(normalize_micro_id(" LOAF_TUCK "), Some("loaf_tuck"));
        assert_eq!(normalize_micro_id("whisker_splay"), Some("whisker_splay"));
        assert_eq!(normalize_micro_id("whisker-splay"), Some("whisker_splay"));
        assert_eq!(normalize_micro_id(" WHISKER_SPLAY "), Some("whisker_splay"));
        assert_eq!(normalize_micro_id("chirp_chatter"), Some("chirp_chatter"));
        assert_eq!(normalize_micro_id("chirp-chatter"), Some("chirp_chatter"));
        assert_eq!(normalize_micro_id(" CHIRP_CHATTER "), Some("chirp_chatter"));
        assert_eq!(normalize_micro_id("cheek_rub"), Some("cheek_rub"));
        assert_eq!(normalize_micro_id("cheek-rub"), Some("cheek_rub"));
        assert_eq!(normalize_micro_id(" CHEEK_RUB "), Some("cheek_rub"));
        assert_eq!(normalize_micro_id("tail_tip_flick"), Some("tail_tip_flick"));
        assert_eq!(normalize_micro_id("tail-tip-flick"), Some("tail_tip_flick"));
        assert_eq!(
            normalize_micro_id(" TAIL_TIP_FLICK "),
            Some("tail_tip_flick")
        );
        assert_eq!(normalize_micro_id("ear_swivel"), Some("ear_swivel"));
        assert_eq!(normalize_micro_id("ear-swivel"), Some("ear_swivel"));
        assert_eq!(normalize_micro_id(" EAR_SWIVEL "), Some("ear_swivel"));
        assert_eq!(normalize_micro_id("paw_tuck_shift"), Some("paw_tuck_shift"));
        assert_eq!(normalize_micro_id("paw-tuck-shift"), Some("paw_tuck_shift"));
        assert_eq!(
            normalize_micro_id(" PAW_TUCK_SHIFT "),
            Some("paw_tuck_shift")
        );
        assert_eq!(normalize_micro_id("chin_stretch"), Some("chin_stretch"));
        assert_eq!(normalize_micro_id("chin-stretch"), Some("chin_stretch"));
        assert_eq!(normalize_micro_id(" CHIN_STRETCH "), Some("chin_stretch"));
        assert_eq!(normalize_micro_id("nose_twitch"), Some("nose_twitch"));
        assert_eq!(normalize_micro_id("nose-twitch"), Some("nose_twitch"));
        assert_eq!(normalize_micro_id(" NOSE_TWITCH "), Some("nose_twitch"));
        assert_eq!(normalize_micro_id("shoulder_roll"), Some("shoulder_roll"));
        assert_eq!(normalize_micro_id("shoulder-roll"), Some("shoulder_roll"));
        assert_eq!(normalize_micro_id(" SHOULDER_ROLL "), Some("shoulder_roll"));
        assert_eq!(normalize_micro_id("unknown_micro"), None);
    }
}
