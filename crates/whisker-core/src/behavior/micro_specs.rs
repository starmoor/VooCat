//! 18 个内置过程微动作的静态只读规格表（槽位分组、宿主掩码、通道与触发率）。

use crate::mind::FlavorReason;

use super::{
    Behavior,
    micro::{BlendMode, Envelope, MICRO_COUNT, MicroGroup, MicroId, MicroSpec},
    spec::{BehaviorMask, ChannelMask},
    state::SpeechCue,
};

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
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
        id: MicroId::EarFlatten,
        group: MicroGroup::Detail,
        hosts: BehaviorMask::of(Behavior::Idle)
            .union(BehaviorMask::of(Behavior::Watch))
            .union(BehaviorMask::of(Behavior::Walk)),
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
    MicroSpec {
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
    },
];

const _: () = {
    let mut i = 0;
    while i < MICRO_COUNT {
        assert!(MicroId::ALL[i].index() == i);
        assert!(SPECS[i].id.index() == i);
        i += 1;
    }
};
