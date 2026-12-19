//! 27 个内置过程微动作的静态只读规格表（槽位分组、宿主掩码、通道与触发率）。
//! 子模块导航：睡梦踢腿、踩键盘、舔毛停顿、沿边悬垂与歪头观察规格常量见 `micro_specs/extra.rs`；ID-39 扩展的轻细节组微动作规格常量见 `micro_specs/detail.rs`。

use crate::mind::FlavorReason;

use super::{
    Behavior,
    micro::{BlendMode, Envelope, MICRO_COUNT, MicroGroup, MicroId, MicroSpec},
    spec::{BehaviorMask, ChannelMask},
    state::SpeechCue,
};

mod detail;
mod extra;

pub(super) const SPECS: [MicroSpec; MICRO_COUNT] = [
    MicroSpec {
        id: MicroId::EarTwitch,
        group: MicroGroup::Detail,
        hosts: BehaviorMask::of(Behavior::Idle)
            .union(BehaviorMask::of(Behavior::Watch))
            .union(BehaviorMask::of(Behavior::Walk))
            .union(BehaviorMask::of(Behavior::Sleep)),
        min_host_elapsed_ms: 0,
        channels: ChannelMask::EARS,
        base_rate_per_sec: 0.14,
        cooldown_ms: 3500,
        envelope: Envelope {
            attack_ms: 50,
            hold_ms: 150,
            release_ms: 60,
        },
        blend: BlendMode::Additive,
        speech: None,
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::ScruffStruggle,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Held),
        min_host_elapsed_ms: 600,
        channels: ChannelMask::BODY
            .union(ChannelMask::HEAD)
            .union(ChannelMask::EARS)
            .union(ChannelMask::PAWS)
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.28,
        cooldown_ms: 2800,
        envelope: Envelope {
            attack_ms: 120,
            hold_ms: 900,
            release_ms: 180,
        },
        blend: BlendMode::Override,
        speech: Some(SpeechCue {
            reason: FlavorReason::HeldStruggle,
            chance: 0.65,
            cooldown_ms: 90_000,
        }),
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::HeldCurl,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Held),
        min_host_elapsed_ms: 800,
        channels: ChannelMask::BODY
            .union(ChannelMask::EYES)
            .union(ChannelMask::PAWS)
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.20,
        cooldown_ms: 3500,
        envelope: Envelope {
            attack_ms: 180,
            hold_ms: 1100,
            release_ms: 220,
        },
        blend: BlendMode::Override,
        speech: Some(SpeechCue {
            reason: FlavorReason::HeldCalm,
            chance: 0.25,
            cooldown_ms: 120_000,
        }),
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::Sneeze,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Idle)
            .union(BehaviorMask::of(Behavior::Walk))
            .union(BehaviorMask::of(Behavior::Groom)),
        min_host_elapsed_ms: 500,
        channels: ChannelMask::BODY
            .union(ChannelMask::HEAD)
            .union(ChannelMask::EYES),
        base_rate_per_sec: 0.012,
        cooldown_ms: 45_000,
        envelope: Envelope {
            attack_ms: 250,
            hold_ms: 200,
            release_ms: 350,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::Sneeze,
            chance: 0.25,
            cooldown_ms: 120_000,
        }),
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::Stumble,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Walk)
            .union(BehaviorMask::of(Behavior::ChaseCursor))
            .union(BehaviorMask::of(Behavior::ChasePeer)),
        min_host_elapsed_ms: 300,
        channels: ChannelMask::BODY
            .union(ChannelMask::PAWS)
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.025,
        cooldown_ms: 25_000,
        envelope: Envelope {
            attack_ms: 80,
            hold_ms: 170,
            release_ms: 200,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::Stumble,
            chance: 0.20,
            cooldown_ms: 150_000,
        }),
        allow_in_quiet: false,
    },
    MicroSpec {
        id: MicroId::TailGlance,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Idle),
        min_host_elapsed_ms: 1500,
        channels: ChannelMask::HEAD
            .union(ChannelMask::TAIL)
            .union(ChannelMask::GAZE),
        base_rate_per_sec: 0.022,
        cooldown_ms: 30_000,
        envelope: Envelope {
            attack_ms: 180,
            hold_ms: 620,
            release_ms: 200,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::TailGlance,
            chance: 0.12,
            cooldown_ms: 180_000,
        }),
        allow_in_quiet: false,
    },
    extra::DREAM_KICK,
    extra::KEYBOARD_MASH,
    extra::GROOM_PAUSE,
    extra::LEDGE_DANGLE,
    extra::HEAD_TILT,
    detail::SLOW_BLINK,
    detail::PAW_SHAKE,
    detail::EAR_FLATTEN,
    detail::TAIL_WRAP,
    detail::NOSE_LICK,
    detail::BACK_RIPPLE,
    detail::LOAF_TUCK,
    detail::WHISKER_SPLAY,
    detail::CHIRP_CHATTER,
    detail::CHEEK_RUB,
    detail::TAIL_TIP_FLICK,
    detail::EAR_SWIVEL,
    detail::PAW_TUCK_SHIFT,
    detail::CHIN_STRETCH,
    detail::NOSE_TWITCH,
    detail::SHOULDER_ROLL,
];

const _: () = {
    let mut i = 0;
    while i < MICRO_COUNT {
        assert!(MicroId::ALL[i].index() == i);
        assert!(SPECS[i].id.index() == i);
        i += 1;
    }
};
