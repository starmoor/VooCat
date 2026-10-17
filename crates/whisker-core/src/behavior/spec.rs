//! 行为与动作的静态规格表、优先级、打断策略、身体通道位掩码与视线覆盖定义。

use super::Behavior;

/// 行为优先级：数值越大越优先抢占。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// 自主闲逛、发呆、理毛、打哈欠。
    Ambient = 10,
    /// 敲键盘、睡觉、回窝、伸懒腰。
    Routine = 20,
    /// 同伴对看、追同伴、蹭蹭。
    Social = 30,
    /// 盯鼠标、追鼠标、扑、外部 `Perform`。
    Reactive = 40,
    /// 拎起拖拽、下落、跳跃。
    Physical = 50,
}

/// 当前动作被新请求打断的契约。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptPolicy {
    /// 任意请求都可切出。
    Always,
    /// 仅严格更高优先级可打断（需先走完 `min_commit_ms`）。
    HigherOnly,
    /// 同级或更高优先级可打断（需先走完 `min_commit_ms`）。
    SameOrHigher,
    /// 仅物理或隐私抢占可打断。
    PhysicalOnly,
    /// 仅 `DragStart` 可打断。
    HeldOnly,
}

/// 动作的运动学模态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocomotionMode {
    Stationary,
    Grounded,
    Airborne,
    Dragged,
}

/// 身体水平朝向的事实源归属。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadingOwner {
    /// 交由动画层按近处光标停留与冷却转身。
    AnimCursor,
    /// 由当前行为按前进或互动目标设定。
    Action,
    /// 锁定进入时的朝向，不随光标翻身。
    Locked,
}

/// 动作对脚下支撑面的要求。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportReq {
    Any,
    GroundedOnly,
    AirborneOnly,
}

/// 动作请求的渲染帧率档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameRateTier {
    Full60,
    Idle30,
    Sleep12,
}

/// 身体通道位掩码，用 `u16` 零依赖封装（不引入外部 bitflags 依赖）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChannelMask(pub u16);

impl ChannelMask {
    pub const NONE: Self = Self(0);
    pub const BODY: Self = Self(1 << 0);
    pub const HEAD: Self = Self(1 << 1);
    pub const EARS: Self = Self(1 << 2);
    pub const EYES: Self = Self(1 << 3);
    pub const TAIL: Self = Self(1 << 4);
    pub const PAWS: Self = Self(1 << 5);
    pub const HIND: Self = Self(1 << 6);
    pub const PROP: Self = Self(1 << 7);
    pub const GAZE: Self = Self(1 << 8);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// 行为集合位掩码，供微动作声明允许挂载的宿主主行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BehaviorMask(pub u32);

impl BehaviorMask {
    pub const EMPTY: Self = Self(0);

    pub const fn of(behavior: Behavior) -> Self {
        Self(1u32 << behavior.index())
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, behavior: Behavior) -> bool {
        (self.0 & (1u32 << behavior.index())) != 0
    }
}

pub use crate::gaze::GazeOverride;

/// 全屏低打扰等环境氛围策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AmbientPolicy {
    #[default]
    Normal,
    Quiet,
}

/// 单个主行为的静态只读元数据。
#[derive(Debug, Clone, Copy)]
pub struct BehaviorSpec {
    pub id: Behavior,
    pub label: &'static str,
    pub priority: Priority,
    pub interrupt: InterruptPolicy,
    pub min_commit_ms: u64,
    pub locomotion: LocomotionMode,
    pub heading: HeadingOwner,
    pub support: SupportReq,
    pub frame_rate: FrameRateTier,
    pub busy_channels: ChannelMask,
    pub cooldown_ms: u64,
    pub external_allowed: bool,
    pub allow_in_quiet: bool,
}

/// 行为总数，与 `Behavior::index()` 一一对应。
pub const BEHAVIOR_COUNT: usize = 18;

impl Behavior {
    /// 全部主行为按 `index()` 顺序排列，供测试与遍历复用。
    pub const ALL: [Behavior; BEHAVIOR_COUNT] = [
        Behavior::Sleep,
        Behavior::Idle,
        Behavior::Walk,
        Behavior::Watch,
        Behavior::ChaseCursor,
        Behavior::ChasePeer,
        Behavior::Pounce,
        Behavior::Type,
        Behavior::Stretch,
        Behavior::Greet,
        Behavior::Nuzzle,
        Behavior::Held,
        Behavior::Drop,
        Behavior::Groom,
        Behavior::Yawn,
        Behavior::Jump,
        Behavior::Peek,
        Behavior::Knead,
    ];

    /// 用于定长数组与位掩码的紧凑下标。
    pub const fn index(self) -> usize {
        match self {
            Behavior::Sleep => 0,
            Behavior::Idle => 1,
            Behavior::Walk => 2,
            Behavior::Watch => 3,
            Behavior::ChaseCursor => 4,
            Behavior::ChasePeer => 5,
            Behavior::Pounce => 6,
            Behavior::Type => 7,
            Behavior::Stretch => 8,
            Behavior::Greet => 9,
            Behavior::Nuzzle => 10,
            Behavior::Held => 11,
            Behavior::Drop => 12,
            Behavior::Groom => 13,
            Behavior::Yawn => 14,
            Behavior::Jump => 15,
            Behavior::Peek => 16,
            Behavior::Knead => 17,
        }
    }

    /// 返回该行为的静态元数据表项。
    pub const fn spec(self) -> &'static BehaviorSpec {
        &SPECS[self.index()]
    }

    /// 是否为物理强制态（被拎起/下落/跳跃）。
    pub const fn is_physical(self) -> bool {
        matches!(self, Behavior::Held | Behavior::Drop | Behavior::Jump)
    }

    /// 是否抑制密码框捂眼（睡着不叫醒；拖拽、下落与跳跃不中断或滞空）。
    pub const fn suppresses_password_cover(self) -> bool {
        matches!(
            self,
            Behavior::Sleep | Behavior::Held | Behavior::Drop | Behavior::Jump
        )
    }

    /// 返回该行为的默认视线覆盖（不含运行时同伴坐标与微动作覆盖）。
    pub const fn base_gaze_override(self) -> GazeOverride {
        match self {
            Behavior::Sleep => GazeOverride::Suppress,
            Behavior::Type => GazeOverride::Fixed(0.0, 0.55),
            Behavior::Knead => GazeOverride::Fixed(0.0, 0.36),
            Behavior::ChaseCursor | Behavior::Pounce => GazeOverride::LockCursor,
            _ => GazeOverride::Auto,
        }
    }
}

/// 校验请求是否允许按打断策略切出当前动作。
pub fn can_interrupt(
    policy: InterruptPolicy,
    current_priority: Priority,
    elapsed_ms: u64,
    min_commit_ms: u64,
    incoming_priority: Priority,
) -> bool {
    match policy {
        InterruptPolicy::Always => true,
        InterruptPolicy::HigherOnly => {
            elapsed_ms >= min_commit_ms && incoming_priority > current_priority
        }
        InterruptPolicy::SameOrHigher => {
            elapsed_ms >= min_commit_ms && incoming_priority >= current_priority
        }
        InterruptPolicy::PhysicalOnly => incoming_priority >= Priority::Physical,
        InterruptPolicy::HeldOnly => false,
    }
}

const SPECS: [BehaviorSpec; BEHAVIOR_COUNT] = [
    BehaviorSpec {
        id: Behavior::Sleep,
        label: "睡觉",
        priority: Priority::Routine,
        interrupt: InterruptPolicy::HigherOnly,
        min_commit_ms: 0,
        locomotion: LocomotionMode::Stationary,
        heading: HeadingOwner::Locked,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Sleep12,
        busy_channels: ChannelMask::BODY
            .union(ChannelMask::EYES)
            .union(ChannelMask::PROP),
        cooldown_ms: 0,
        external_allowed: false,
        allow_in_quiet: true,
    },
    BehaviorSpec {
        id: Behavior::Idle,
        label: "发呆",
        priority: Priority::Ambient,
        interrupt: InterruptPolicy::Always,
        min_commit_ms: 0,
        locomotion: LocomotionMode::Stationary,
        heading: HeadingOwner::AnimCursor,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Idle30,
        busy_channels: ChannelMask::NONE,
        cooldown_ms: 0,
        external_allowed: false,
        allow_in_quiet: true,
    },
    BehaviorSpec {
        id: Behavior::Walk,
        label: "走动",
        priority: Priority::Ambient,
        interrupt: InterruptPolicy::SameOrHigher,
        min_commit_ms: 0,
        locomotion: LocomotionMode::Grounded,
        heading: HeadingOwner::Action,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Full60,
        busy_channels: ChannelMask::NONE,
        cooldown_ms: 0,
        external_allowed: false,
        allow_in_quiet: false,
    },
    BehaviorSpec {
        id: Behavior::Watch,
        label: "盯着鼠标",
        priority: Priority::Reactive,
        interrupt: InterruptPolicy::SameOrHigher,
        min_commit_ms: 300,
        locomotion: LocomotionMode::Stationary,
        heading: HeadingOwner::AnimCursor,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Idle30,
        busy_channels: ChannelMask::NONE,
        cooldown_ms: 0,
        external_allowed: true,
        allow_in_quiet: false,
    },
    BehaviorSpec {
        id: Behavior::ChaseCursor,
        label: "追鼠标",
        priority: Priority::Reactive,
        interrupt: InterruptPolicy::PhysicalOnly,
        min_commit_ms: 0,
        locomotion: LocomotionMode::Grounded,
        heading: HeadingOwner::Action,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Full60,
        busy_channels: ChannelMask::GAZE,
        cooldown_ms: 0,
        external_allowed: false,
        allow_in_quiet: false,
    },
    BehaviorSpec {
        id: Behavior::ChasePeer,
        label: "追同伴",
        priority: Priority::Social,
        interrupt: InterruptPolicy::HigherOnly,
        min_commit_ms: 400,
        locomotion: LocomotionMode::Grounded,
        heading: HeadingOwner::Action,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Full60,
        busy_channels: ChannelMask::GAZE,
        cooldown_ms: 0,
        external_allowed: false,
        allow_in_quiet: false,
    },
    BehaviorSpec {
        id: Behavior::Pounce,
        label: "扑",
        priority: Priority::Reactive,
        interrupt: InterruptPolicy::PhysicalOnly,
        min_commit_ms: 0,
        locomotion: LocomotionMode::Stationary,
        heading: HeadingOwner::Locked,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Full60,
        busy_channels: ChannelMask::BODY
            .union(ChannelMask::PAWS)
            .union(ChannelMask::GAZE),
        cooldown_ms: 0,
        external_allowed: true,
        allow_in_quiet: false,
    },
    BehaviorSpec {
        id: Behavior::Type,
        label: "敲键盘",
        priority: Priority::Routine,
        interrupt: InterruptPolicy::HigherOnly,
        min_commit_ms: 1500,
        locomotion: LocomotionMode::Stationary,
        heading: HeadingOwner::Locked,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Full60,
        busy_channels: ChannelMask::PROP.union(ChannelMask::GAZE),
        cooldown_ms: super::TYPE_COOLDOWN_MS,
        external_allowed: true,
        allow_in_quiet: false,
    },
    BehaviorSpec {
        id: Behavior::Stretch,
        label: "伸懒腰",
        priority: Priority::Routine,
        interrupt: InterruptPolicy::HigherOnly,
        min_commit_ms: 500,
        locomotion: LocomotionMode::Stationary,
        heading: HeadingOwner::Locked,
        support: SupportReq::GroundedOnly,
        frame_rate: FrameRateTier::Full60,
        busy_channels: ChannelMask::BODY.union(ChannelMask::PAWS),
        cooldown_ms: 0,
        external_allowed: true,
        allow_in_quiet: true,
    },
    BehaviorSpec {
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
    },
    BehaviorSpec {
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
    },
    BehaviorSpec {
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
    },
    BehaviorSpec {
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
    },
    BehaviorSpec {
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
        cooldown_ms: super::GROOM_COOLDOWN_MS,
        external_allowed: true,
        allow_in_quiet: true,
    },
    BehaviorSpec {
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
        cooldown_ms: super::YAWN_COOLDOWN_MS,
        external_allowed: true,
        allow_in_quiet: true,
    },
    BehaviorSpec {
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
        cooldown_ms: super::JUMP_COOLDOWN_MS,
        external_allowed: false,
        allow_in_quiet: true,
    },
    BehaviorSpec {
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
        cooldown_ms: super::PEEK_COOLDOWN_MS,
        external_allowed: false,
        allow_in_quiet: false,
    },
    BehaviorSpec {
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
        cooldown_ms: super::KNEAD_COOLDOWN_MS,
        external_allowed: true,
        allow_in_quiet: true,
    },
];

const _: () = {
    let mut i = 0;
    while i < BEHAVIOR_COUNT {
        assert!(Behavior::ALL[i].index() == i);
        assert!(SPECS[i].id.index() == i);
        i += 1;
    }
};
