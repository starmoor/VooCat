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

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// 说一句话。截断与时长由内核定。
    Say {
        text: String,
    },
    Act {
        action: Action,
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
