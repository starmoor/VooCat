//! ID-39 扩展的轻细节组（`MicroGroup::Detail`）微动作静态规格常量。

use super::super::{
    Behavior,
    micro::{BlendMode, Envelope, MicroGroup, MicroId, MicroSpec},
    spec::{BehaviorMask, ChannelMask},
};

pub(super) const SLOW_BLINK: MicroSpec = MicroSpec {
    id: MicroId::SlowBlink,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle)
        .union(BehaviorMask::of(Behavior::Watch))
        .union(BehaviorMask::of(Behavior::Groom)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::EYES
        .union(ChannelMask::HEAD)
        .union(ChannelMask::EARS),
    base_rate_per_sec: 0.045,
    cooldown_ms: 14_000,
    envelope: Envelope {
        attack_ms: 420,
        hold_ms: 320,
        release_ms: 460,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const PAW_SHAKE: MicroSpec = MicroSpec {
    id: MicroId::PawShake,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle)
        .union(BehaviorMask::of(Behavior::Watch))
        .union(BehaviorMask::of(Behavior::Groom)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::PAWS
        .union(ChannelMask::HEAD)
        .union(ChannelMask::BODY),
    base_rate_per_sec: 0.04,
    cooldown_ms: 15_000,
    envelope: Envelope {
        attack_ms: 100,
        hold_ms: 420,
        release_ms: 160,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const EAR_FLATTEN: MicroSpec = MicroSpec {
    id: MicroId::EarFlatten,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle)
        .union(BehaviorMask::of(Behavior::Watch))
        .union(BehaviorMask::of(Behavior::Walk))
        .union(BehaviorMask::of(Behavior::Knead))
        .union(BehaviorMask::of(Behavior::Groom)),
    min_host_elapsed_ms: 1000,
    channels: ChannelMask::EARS
        .union(ChannelMask::HEAD)
        .union(ChannelMask::EYES),
    base_rate_per_sec: 0.035,
    cooldown_ms: 15_000,
    envelope: Envelope {
        attack_ms: 140,
        hold_ms: 520,
        release_ms: 260,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const TAIL_WRAP: MicroSpec = MicroSpec {
    id: MicroId::TailWrap,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::TAIL
        .union(ChannelMask::BODY)
        .union(ChannelMask::HEAD)
        .union(ChannelMask::EARS),
    base_rate_per_sec: 0.045,
    cooldown_ms: 18_000,
    envelope: Envelope {
        attack_ms: 260,
        hold_ms: 900,
        release_ms: 280,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const NOSE_LICK: MicroSpec = MicroSpec {
    id: MicroId::NoseLick,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle)
        .union(BehaviorMask::of(Behavior::Watch))
        .union(BehaviorMask::of(Behavior::Groom)),
    min_host_elapsed_ms: 1200,
    channels: ChannelMask::HEAD
        .union(ChannelMask::EYES)
        .union(ChannelMask::EARS),
    base_rate_per_sec: 0.04,
    cooldown_ms: 14_000,
    envelope: Envelope {
        attack_ms: 90,
        hold_ms: 260,
        release_ms: 130,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const BACK_RIPPLE: MicroSpec = MicroSpec {
    id: MicroId::BackRipple,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::BODY
        .union(ChannelMask::EARS)
        .union(ChannelMask::TAIL),
    base_rate_per_sec: 0.035,
    cooldown_ms: 16_000,
    envelope: Envelope {
        attack_ms: 70,
        hold_ms: 280,
        release_ms: 110,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const LOAF_TUCK: MicroSpec = MicroSpec {
    id: MicroId::LoafTuck,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::PAWS
        .union(ChannelMask::BODY)
        .union(ChannelMask::EARS),
    base_rate_per_sec: 0.04,
    cooldown_ms: 18_000,
    envelope: Envelope {
        attack_ms: 320,
        hold_ms: 960,
        release_ms: 320,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const WHISKER_SPLAY: MicroSpec = MicroSpec {
    id: MicroId::WhiskerSplay,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1400,
    channels: ChannelMask::HEAD
        .union(ChannelMask::EARS)
        .union(ChannelMask::EYES),
    base_rate_per_sec: 0.04,
    cooldown_ms: 16_000,
    envelope: Envelope {
        attack_ms: 160,
        hold_ms: 560,
        release_ms: 220,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const CHIRP_CHATTER: MicroSpec = MicroSpec {
    id: MicroId::ChirpChatter,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Watch).union(BehaviorMask::of(Behavior::Idle)),
    min_host_elapsed_ms: 1400,
    channels: ChannelMask::HEAD
        .union(ChannelMask::EARS)
        .union(ChannelMask::EYES),
    base_rate_per_sec: 0.035,
    cooldown_ms: 17_000,
    envelope: Envelope {
        attack_ms: 120,
        hold_ms: 600,
        release_ms: 180,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const CHEEK_RUB: MicroSpec = MicroSpec {
    id: MicroId::CheekRub,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1500,
    channels: ChannelMask::HEAD
        .union(ChannelMask::EARS)
        .union(ChannelMask::EYES),
    base_rate_per_sec: 0.035,
    cooldown_ms: 18_000,
    envelope: Envelope {
        attack_ms: 200,
        hold_ms: 680,
        release_ms: 240,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const TAIL_TIP_FLICK: MicroSpec = MicroSpec {
    id: MicroId::TailTipFlick,
    group: MicroGroup::Detail,
    hosts: BehaviorMask::of(Behavior::Idle).union(BehaviorMask::of(Behavior::Watch)),
    min_host_elapsed_ms: 1200,
    channels: ChannelMask::TAIL,
    base_rate_per_sec: 0.05,
    cooldown_ms: 12_000,
    envelope: Envelope {
        attack_ms: 110,
        hold_ms: 340,
        release_ms: 230,
    },
    blend: BlendMode::Additive,
    speech: None,
    allow_in_quiet: true,
};

pub(super) const EAR_SWIVEL: MicroSpec = MicroSpec {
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

pub(super) const PAW_TUCK_SHIFT: MicroSpec = MicroSpec {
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

pub(super) const CHIN_STRETCH: MicroSpec = MicroSpec {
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

pub(super) const NOSE_TWITCH: MicroSpec = MicroSpec {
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

pub(super) const SHOULDER_ROLL: MicroSpec = MicroSpec {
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
