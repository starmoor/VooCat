//! 后半段 9 个主行为（`Greet` 至 `Knead`）的静态只读规格常量。

use super::super::super::{
    Behavior, GROOM_COOLDOWN_MS, JUMP_COOLDOWN_MS, KNEAD_COOLDOWN_MS, PEEK_COOLDOWN_MS,
    YAWN_COOLDOWN_MS,
};
use super::super::{
    BehaviorSpec, ChannelMask, FrameRateTier, HeadingOwner, InterruptPolicy, LocomotionMode,
    Priority, SupportReq,
};

pub(super) const GREET: BehaviorSpec = BehaviorSpec {
    id: Behavior::Greet,
    label: "对看",
    priority: Priority::Social,
    interrupt: InterruptPolicy::HigherOnly,
    min_commit_ms: 400,
    locomotion: LocomotionMode::Stationary,
    heading: HeadingOwner::Action,
    support: SupportReq::GroundedOnly,
    frame_rate: FrameRateTier::Idle30,
    busy_channels: ChannelMask::GAZE,
    cooldown_ms: 0,
    external_allowed: false,
    allow_in_quiet: false,
};

pub(super) const NUZZLE: BehaviorSpec = BehaviorSpec {
    id: Behavior::Nuzzle,
    label: "蹭蹭",
    priority: Priority::Social,
    interrupt: InterruptPolicy::HigherOnly,
    min_commit_ms: 600,
    locomotion: LocomotionMode::Stationary,
    heading: HeadingOwner::Action,
    support: SupportReq::GroundedOnly,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::BODY
        .union(ChannelMask::HEAD)
        .union(ChannelMask::GAZE),
    cooldown_ms: 0,
    external_allowed: false,
    allow_in_quiet: false,
};

pub(super) const HELD: BehaviorSpec = BehaviorSpec {
    id: Behavior::Held,
    label: "被拎起",
    priority: Priority::Physical,
    interrupt: InterruptPolicy::HeldOnly,
    min_commit_ms: 0,
    locomotion: LocomotionMode::Dragged,
    heading: HeadingOwner::Locked,
    support: SupportReq::Any,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::PROP,
    cooldown_ms: 0,
    external_allowed: false,
    allow_in_quiet: true,
};

pub(super) const DROP: BehaviorSpec = BehaviorSpec {
    id: Behavior::Drop,
    label: "下落",
    priority: Priority::Physical,
    interrupt: InterruptPolicy::HeldOnly,
    min_commit_ms: 0,
    locomotion: LocomotionMode::Airborne,
    heading: HeadingOwner::Locked,
    support: SupportReq::Any,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::BODY
        .union(ChannelMask::PAWS)
        .union(ChannelMask::PROP),
    cooldown_ms: 0,
    external_allowed: false,
    allow_in_quiet: true,
};

pub(super) const GROOM: BehaviorSpec = BehaviorSpec {
    id: Behavior::Groom,
    label: "理毛",
    priority: Priority::Ambient,
    interrupt: InterruptPolicy::HigherOnly,
    min_commit_ms: 800,
    locomotion: LocomotionMode::Stationary,
    heading: HeadingOwner::Locked,
    support: SupportReq::GroundedOnly,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::PROP,
    cooldown_ms: GROOM_COOLDOWN_MS,
    external_allowed: true,
    allow_in_quiet: true,
};

pub(super) const YAWN: BehaviorSpec = BehaviorSpec {
    id: Behavior::Yawn,
    label: "打哈欠",
    priority: Priority::Ambient,
    interrupt: InterruptPolicy::HigherOnly,
    min_commit_ms: 400,
    locomotion: LocomotionMode::Stationary,
    heading: HeadingOwner::Locked,
    support: SupportReq::GroundedOnly,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::HEAD
        .union(ChannelMask::EYES)
        .union(ChannelMask::PROP),
    cooldown_ms: YAWN_COOLDOWN_MS,
    external_allowed: true,
    allow_in_quiet: true,
};

pub(super) const JUMP: BehaviorSpec = BehaviorSpec {
    id: Behavior::Jump,
    label: "跳跃",
    priority: Priority::Physical,
    interrupt: InterruptPolicy::HeldOnly,
    min_commit_ms: 0,
    locomotion: LocomotionMode::Airborne,
    heading: HeadingOwner::Action,
    support: SupportReq::Any,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::BODY
        .union(ChannelMask::PAWS)
        .union(ChannelMask::PROP),
    cooldown_ms: JUMP_COOLDOWN_MS,
    external_allowed: false,
    allow_in_quiet: true,
};

pub(super) const PEEK: BehaviorSpec = BehaviorSpec {
    id: Behavior::Peek,
    label: "探头",
    priority: Priority::Ambient,
    interrupt: InterruptPolicy::HigherOnly,
    min_commit_ms: 400,
    locomotion: LocomotionMode::Stationary,
    heading: HeadingOwner::Locked,
    support: SupportReq::GroundedOnly,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::BODY
        .union(ChannelMask::HEAD)
        .union(ChannelMask::PAWS)
        .union(ChannelMask::PROP),
    cooldown_ms: PEEK_COOLDOWN_MS,
    external_allowed: false,
    allow_in_quiet: false,
};

pub(super) const KNEAD: BehaviorSpec = BehaviorSpec {
    id: Behavior::Knead,
    label: "踩奶",
    priority: Priority::Ambient,
    interrupt: InterruptPolicy::HigherOnly,
    min_commit_ms: 800,
    locomotion: LocomotionMode::Stationary,
    heading: HeadingOwner::Locked,
    support: SupportReq::GroundedOnly,
    frame_rate: FrameRateTier::Full60,
    busy_channels: ChannelMask::PAWS.union(ChannelMask::PROP),
    cooldown_ms: KNEAD_COOLDOWN_MS,
    external_allowed: true,
    allow_in_quiet: true,
};
