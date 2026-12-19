//! ID-39 扩展轻细节组（`MicroGroup::Detail`）其余五项微动作静态规格常量。

use super::super::super::{
    Behavior,
    micro::{BlendMode, Envelope, MicroGroup, MicroId, MicroSpec},
    spec::{BehaviorMask, ChannelMask},
};

pub(in super::super) const EAR_SWIVEL: MicroSpec = MicroSpec {
    id: MicroId::EarSwivel,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle)
        .union(BehaviorMask::of(Behavior::Watch))
        .union(BehaviorMask::of(Behavior::Sleep)),
    min_host_elapsed_ms: 1000,
    channels: ChannelMask::EARS.union(ChannelMask::HEAD),
    base_rate_per_sec: 0.045,
    cooldown_ms: 14_000,
    envelope: Envelope {
        attack_ms: 140,
        hold_ms: 520,
        release_ms: 220,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(in super::super) const PAW_TUCK_SHIFT: MicroSpec = MicroSpec {
    id: MicroId::PawTuckShift,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Sleep)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::PAWS.union(ChannelMask::BODY),
    base_rate_per_sec: 0.04,
    cooldown_ms: 18_000,
    envelope: Envelope {
        attack_ms: 180,
        hold_ms: 560,
        release_ms: 240,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(in super::super) const CHIN_STRETCH: MicroSpec = MicroSpec {
    id: MicroId::ChinStretch,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::HEAD.union(ChannelMask::BODY),
    base_rate_per_sec: 0.04,
    cooldown_ms: 18_000,
    envelope: Envelope {
        attack_ms: 240,
        hold_ms: 680,
        release_ms: 280,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(in super::super) const NOSE_TWITCH: MicroSpec = MicroSpec {
    id: MicroId::NoseTwitch,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1400,
    channels: ChannelMask::HEAD,
    base_rate_per_sec: 0.045,
    cooldown_ms: 16_000,
    envelope: Envelope {
        attack_ms: 180,
        hold_ms: 540,
        release_ms: 220,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(in super::super) const SHOULDER_ROLL: MicroSpec = MicroSpec {
    id: MicroId::ShoulderRoll,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1600,
    channels: ChannelMask::BODY.union(ChannelMask::HEAD),
    base_rate_per_sec: 0.035,
    cooldown_ms: 20_000,
    envelope: Envelope {
        attack_ms: 240,
        hold_ms: 640,
        release_ms: 260,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};
