//! 过程微动作扩展规格常量：睡梦踢腿、踩键盘、舔毛停顿、沿边悬垂与歪头观察。

use crate::mind::FlavorReason;

use super::{
    Behavior, BehaviorMask, BlendMode, ChannelMask, Envelope, MicroGroup, MicroId, MicroSpec,
    SpeechCue,
};

pub(super) const DREAM_KICK: MicroSpec = MicroSpec {
    id: MicroId::DreamKick,
    group: MicroGroup::Expressive,
    hosts: BehaviorMask::of(Behavior::Sleep),
    min_host_elapsed_ms: 30_000,
    channels: ChannelMask::PAWS
        .union(ChannelMask::HIND)
        .union(ChannelMask::TAIL),
    base_rate_per_sec: 0.028,
    cooldown_ms: 20_000,
    envelope: Envelope {
        attack_ms: 100,
        hold_ms: 420,
        release_ms: 180,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const KEYBOARD_MASH: MicroSpec = MicroSpec {
    id: MicroId::KeyboardMash,
    group: MicroGroup::Expressive,
    hosts: BehaviorMask::of(Behavior::Type),
    min_host_elapsed_ms: 400,
    channels: ChannelMask::HEAD.union(ChannelMask::PAWS),
    base_rate_per_sec: 0.14,
    cooldown_ms: 6000,
    envelope: Envelope {
        attack_ms: 120,
        hold_ms: 900,
        release_ms: 180,
    },
    blend: BlendMode::Additive,
    speech: Some(SpeechCue {
        reason: FlavorReason::TypeMash,
        chance: 0.18,
        cooldown_ms: 150_000,
    }),
    allow_in_quiet: false,
};

pub(super) const GROOM_PAUSE: MicroSpec = MicroSpec {
    id: MicroId::GroomPause,
    group: MicroGroup::Expressive,
    hosts: BehaviorMask::of(Behavior::Groom),
    min_host_elapsed_ms: 2000,
    channels: ChannelMask::HEAD
        .union(ChannelMask::EYES)
        .union(ChannelMask::PAWS)
        .union(ChannelMask::GAZE),
    base_rate_per_sec: 0.10,
    cooldown_ms: 10_000,
    envelope: Envelope {
        attack_ms: 90,
        hold_ms: 760,
        release_ms: 150,
    },
    blend: BlendMode::Override,
    speech: Some(SpeechCue {
        reason: FlavorReason::GroomPause,
        chance: 0.12,
        cooldown_ms: 180_000,
    }),
    allow_in_quiet: true,
};

pub(super) const LEDGE_DANGLE: MicroSpec = MicroSpec {
    id: MicroId::LedgeDangle,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 800,
    channels: ChannelMask::BODY
        .union(ChannelMask::HEAD)
        .union(ChannelMask::TAIL)
        .union(ChannelMask::EYES)
        .union(ChannelMask::GAZE),
    base_rate_per_sec: 0.22,
    cooldown_ms: 6000,
    envelope: Envelope {
        attack_ms: 220,
        hold_ms: 900,
        release_ms: 280,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const HEAD_TILT: MicroSpec = MicroSpec {
    id: MicroId::HeadTilt,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1200,
    channels: ChannelMask::HEAD.union(ChannelMask::TAIL),
    base_rate_per_sec: 0.10,
    cooldown_ms: 10_000,
    envelope: Envelope {
        attack_ms: 260,
        hold_ms: 950,
        release_ms: 340,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};
