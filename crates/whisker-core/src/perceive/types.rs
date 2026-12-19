//! 感知层公共数据模型：在场状态、焦点时段、可见窗口、传感器信号与生命周期事件。

use crate::{apps::Category, geom::Rect, time::UnixMs};

/// 用户此刻在不在、在干什么程度的在场。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// 刚有过输入。
    Active,
    /// 几分钟没碰键鼠，但还没走远。
    Idle,
    /// 很久没输入，或者锁屏、断开之前就走了。
    Away,
    Locked,
    /// 远程桌面断开，桌面还在但没人看。
    Disconnected,
}

impl Presence {
    /// 中文名，给日志与命令行用。
    pub fn label(self) -> &'static str {
        match self {
            Presence::Active => "活跃",
            Presence::Idle => "发呆",
            Presence::Away => "离开",
            Presence::Locked => "锁屏",
            Presence::Disconnected => "远程断开",
        }
    }
}

/// 一次鼠标活动的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Move,
    Click,
    Wheel,
}

/// 一次离开的记录：什么时候走的，什么时候回来的。走的时间取走开前最后一次输入的时刻。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Away {
    pub left: UnixMs,
    pub back: UnixMs,
}

/// 一个前台窗口持续占用焦点的时段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusSpan {
    pub app: String,
    pub category: Category,
    /// 窗口标题。可能带隐私，只落本机盘。
    pub title: String,
    pub start: UnixMs,
    pub end: UnixMs,
}

impl FocusSpan {
    pub fn duration_ms(&self) -> u64 {
        self.end.0.saturating_sub(self.start.0)
    }
}

/// 一个可见的顶层窗口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u64,
    /// 所属进程 ID，用于防 Windows HWND 回收复用误认。
    pub pid: u32,
    pub rect: Rect,
    pub title: String,
    pub app: String,
    pub category: Category,
    /// 是否最小化。
    pub minimized: bool,
    /// 是否全屏盖住它所在的显示器，游戏与视频常见。
    pub fullscreen: bool,
}

/// 行为层与认知层关心的“刚刚发生了什么”。攒在 `World` 里，每拍现状事件时心思先看一遍，
/// 之后运行时用 `World::take_signals` 取走。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    PresenceChanged {
        from: Presence,
        to: Presence,
    },
    /// 离开后回来，附带离开的那一段。
    Returned(Box<Away>),
    FocusCategoryChanged {
        from: Option<Category>,
        to: Category,
    },
    /// 连续工作满了一个新的刻度，分钟数。
    WorkStreak(u32),
    /// 睡眠醒来，附带睡了多久。
    Resumed {
        slept_ms: u64,
    },
    /// 电脑重启后实例第一次启动。
    Booted,
    Session(Lifecycle),
}

/// 会话与电源的生命周期事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifecycle {
    Lock,
    Unlock,
    RemoteConnect,
    RemoteDisconnect,
    Suspend,
    Resume,
    /// 电脑重启后实例第一次启动，由运行时在载入存档时判断。
    Boot,
}
