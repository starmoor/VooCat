//! 心思的说话意图与原因定义：原因键名、插曲台词枚举与优先级档位。

use crate::stats::Action;

/// 一次想说话，以及说话时猫顺手做的事。`text` 只有手动提醒才有内容，别的原因它是空的，话由 mod 给。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    pub text: String,
    /// 显示多久，毫秒。
    pub ms: u64,
    /// 说话时猫自己的动作，比如提醒主人喝水时它也去喝。
    pub with: Option<Action>,
    /// 为什么说这句。大模型接手时要知道刚发生了什么。
    pub reason: Reason,
}

/// 猫想说话的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// 主人回来了，离开了多少分钟，是哪一种回来。
    Returned {
        minutes: u64,
        back: Back,
    },
    /// 连续工作满多少分钟。
    WorkStreak {
        minutes: u32,
    },
    /// 电脑睡了多少分钟后醒来。
    Resumed {
        minutes: u64,
    },
    Water,
    /// 一天的第一次照面，电脑重启后也算。
    Morning,
    /// 手动设的定时提醒。
    Reminder {
        id: String,
    },
    /// 猫自己饿了或渴了。
    Hungry,
    Thirsty,
    /// 主人摸了它、喂了它或者陪它玩。
    Petted {
        action: Action,
    },
    /// 动作或微动作附带的轻量插曲台词（不走大模型、不顶气泡、不叫醒睡猫）。
    Flavor(FlavorReason),
}

/// 内置 `Flavor` 台词原因总数，与 `FlavorReason::index()` 一一对应。
pub const FLAVOR_COUNT: usize = 11;

/// 动作/微动作插曲台词键，对应 `default-lines/init.lua` 中的 11 组台词池。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlavorReason {
    HeldCalm,
    HeldStruggle,
    Dropped,
    Sneeze,
    Stumble,
    TailGlance,
    TypeMash,
    GroomPause,
    Groom,
    Yawn,
    Dizzy,
}

impl FlavorReason {
    /// 全部 11 个插曲台词原因按固定下标顺序排列。
    pub const ALL: [FlavorReason; FLAVOR_COUNT] = [
        FlavorReason::HeldCalm,
        FlavorReason::HeldStruggle,
        FlavorReason::Dropped,
        FlavorReason::Sneeze,
        FlavorReason::Stumble,
        FlavorReason::TailGlance,
        FlavorReason::TypeMash,
        FlavorReason::GroomPause,
        FlavorReason::Groom,
        FlavorReason::Yawn,
        FlavorReason::Dizzy,
    ];

    /// 紧凑数组下标。
    pub const fn index(self) -> usize {
        match self {
            FlavorReason::HeldCalm => 0,
            FlavorReason::HeldStruggle => 1,
            FlavorReason::Dropped => 2,
            FlavorReason::Sneeze => 3,
            FlavorReason::Stumble => 4,
            FlavorReason::TailGlance => 5,
            FlavorReason::TypeMash => 6,
            FlavorReason::GroomPause => 7,
            FlavorReason::Groom => 8,
            FlavorReason::Yawn => 9,
            FlavorReason::Dizzy => 10,
        }
    }

    /// 给 mod `speech` 钩子与日志使用的稳定键名。
    pub const fn key(self) -> &'static str {
        match self {
            FlavorReason::HeldCalm => "held_calm",
            FlavorReason::HeldStruggle => "held_struggle",
            FlavorReason::Dropped => "dropped",
            FlavorReason::Sneeze => "sneeze",
            FlavorReason::Stumble => "stumble",
            FlavorReason::TailGlance => "tail_glance",
            FlavorReason::TypeMash => "type_mash",
            FlavorReason::GroomPause => "groom_pause",
            FlavorReason::Groom => "groom",
            FlavorReason::Yawn => "yawn",
            FlavorReason::Dizzy => "dizzy",
        }
    }
}

const _: () = {
    let mut i = 0;
    while i < FLAVOR_COUNT {
        assert!(FlavorReason::ALL[i].index() == i);
        i += 1;
    }
};

/// 说话意图分级，决定运行时是否交给大模型改写以及是否允许覆盖气泡。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakTier {
    /// 饿渴或用户手动提醒。
    Urgent,
    /// 问候、回来、久坐、喝水与照顾反应。
    Reaction,
    /// 动作/微动作插曲台词：不送大模型、丢弃全部副作用意图（如 `Say`/`Act`/`Remember`/`SetReminder`）、不拉长显示下限。
    Flavor,
}

/// 回来的哪一种，按时段与离开的时长定。内核只定到这一步，说什么话由 mod 按它挑。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// 午饭时段回来，走的时间不超过一顿饭。
    Lunch,
    /// 晚饭时段回来，走的时间不超过一顿饭。
    Dinner,
    /// 出去久了，好久不见。
    Long,
    /// 其余的回来，打个招呼。
    Short,
}

impl Reason {
    /// 这一类话的名字。默认台词的 mod 按它挑话，日志与 `voocat status` 也用它。
    pub fn key(&self) -> &'static str {
        match self {
            Reason::Returned {
                back: Back::Lunch, ..
            } => "returned_lunch",
            Reason::Returned {
                back: Back::Dinner, ..
            } => "returned_dinner",
            Reason::Returned {
                back: Back::Long, ..
            } => "returned_long",
            Reason::Returned {
                back: Back::Short, ..
            } => "returned",
            Reason::WorkStreak { .. } => "work_streak",
            Reason::Resumed { .. } => "resumed",
            Reason::Water => "water",
            Reason::Morning => "morning",
            Reason::Reminder { .. } => "reminder",
            Reason::Hungry => "hungry",
            Reason::Thirsty => "thirsty",
            Reason::Petted { .. } => "petted",
            Reason::Flavor(flavor) => flavor.key(),
        }
    }

    /// 返回该说话原因的优先级档位。
    pub fn speak_tier(&self) -> SpeakTier {
        match self {
            Reason::Hungry | Reason::Thirsty | Reason::Reminder { .. } => SpeakTier::Urgent,
            Reason::Flavor(_) => SpeakTier::Flavor,
            Reason::Returned { .. }
            | Reason::WorkStreak { .. }
            | Reason::Resumed { .. }
            | Reason::Water
            | Reason::Morning
            | Reason::Petted { .. } => SpeakTier::Reaction,
        }
    }
}
