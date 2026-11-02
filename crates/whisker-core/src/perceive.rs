//! 感知状态机：把传感器事件攒成“现在是什么情况”。光标、输入活跃度、焦点时段、在场状态、电源。
//! 只做轻量推断，不决定行为；行为层通过 `Perception` 与 `Signal` 读结论。

use std::collections::VecDeque;

use crate::{
    apps::{AppInfo, Category},
    geom::{Point, Rect},
    time::{MonoMs, UnixMs},
};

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

/// 进入 Idle 与 Away 的无输入阈值。
const IDLE_AFTER_MS: u64 = 5 * 60 * 1000;
const AWAY_AFTER_MS: u64 = 15 * 60 * 1000;
/// 焦点时段短于这个数会被并进前一段，来回切窗口不算换事。
const MIN_SPAN_MS: u64 = 2000;
/// 活跃度减半的时间。十秒没输入就忘掉一半。
const ACTIVITY_HALF_LIFE_MS: f64 = 10_000.0;
/// 单拍最多计入的时长。睡眠或卡顿造成的空档不算成工作时间。
/// 节拍约 83 毫秒一次，这个上限只在主循环被卡住时才碰到，宁可少算。
const MAX_DT_MS: u64 = 5_000;
/// 光标速度平滑系数。
const SPEED_SMOOTH: f32 = 0.2;
/// 相邻两个采样至少隔这么久才拿来量速度。轮询率高的鼠标一两毫秒就报一次位置，逐拍量出来全是舍入噪声，
/// 所以挨得近的采样先攒着，基准不动，凑够这么久再一起算。
const MIN_SPEED_SAMPLE_MS: u64 = 8;
/// 隔了这么久以上的一次移动不算连续移动，只换基准不记速度。
const MAX_SPEED_SAMPLE_MS: u64 = 1000;
/// 一毫秒挪过这么多像素不是手在动，比如程序改了光标位置。同样只换基准，不然下一次量速度会量出一次瞬移。
/// 按人手急甩的速度估算离这条线还很远，未实测。
const WARP_PX_PER_MS: f32 = 200.0;
/// 工作刻度的粒度，分钟。
pub const WORK_STREAK_STEP_MIN: u32 = 25;

#[derive(Debug, Clone)]
pub struct Perception {
    pub cursor: Option<Point>,
    /// 平滑后的光标速度，像素每秒。
    pub cursor_speed: f32,
    /// 0 到 1 的近期输入活跃度。
    pub activity: f64,
    pub idle_ms: u64,
    pub presence: Presence,
    pub presence_since: UnixMs,
    pub focus: Option<FocusSpan>,
    /// 当前前台窗口的屏幕矩形，注视活动窗口用。
    pub focus_rect: Option<Rect>,
    /// 前台焦点是否落在密码框里。
    pub password_focus: bool,
    /// 正在累积但还没确认的时段。确认后交给 `closed`。
    pending: Option<FocusSpan>,
    /// 已确认的时段，等持久化。每拍由 `World` 取走。
    closed: VecDeque<FocusSpan>,
    pub windows: Vec<WindowInfo>,
    /// 连续工作的累计毫秒。只数主人在场且焦点在工作类目上的时间，
    /// 发呆、离开或不碰工作窗口超过五分钟就清零。
    work_ms: u64,
    work_streak_announced: u32,
    last_work_at: Option<UnixMs>,
    /// 这一次离开前最后一次输入的时刻，回来时随 `Returned` 交出去。
    left_at: Option<UnixMs>,
    /// 电脑睡下去的时刻，用来算睡了多久。
    suspended_at: Option<UnixMs>,
    /// 输入设备能不能读到。锁屏或远程桌面断开时读不到。
    pub input_available: bool,
    last_cursor: Option<(Point, MonoMs)>,
    last_tick_at: Option<MonoMs>,
}

impl Default for Perception {
    fn default() -> Self {
        Self::new()
    }
}

impl Perception {
    pub fn new() -> Perception {
        Perception {
            cursor: None,
            cursor_speed: 0.0,
            activity: 0.0,
            idle_ms: 0,
            presence: Presence::Active,
            presence_since: UnixMs(0),
            focus: None,
            focus_rect: None,
            password_focus: false,
            pending: None,
            closed: VecDeque::new(),
            windows: Vec::new(),
            work_ms: 0,
            work_streak_announced: 0,
            last_work_at: None,
            left_at: None,
            suspended_at: None,
            input_available: true,
            last_cursor: None,
            last_tick_at: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn closed_is_empty(&self) -> bool {
        self.closed.is_empty()
    }

    /// 连续工作的累计毫秒。
    pub fn work_ms(&self) -> u64 {
        self.work_ms
    }

    pub fn take_closed_spans(&mut self) -> Vec<FocusSpan> {
        self.closed.drain(..).collect()
    }

    /// 光标动了。速度只在时间与位移都合理时更新，免得瞬移算成高速。
    pub fn cursor_moved(&mut self, pos: Point, now: MonoMs) {
        let mut anchor = Some((pos, now));
        if let Some((last, at)) = self.last_cursor {
            let dt_ms = now.0.saturating_sub(at.0);
            if dt_ms > MAX_SPEED_SAMPLE_MS {
                // 隔得太久：只换基准。
            } else if dt_ms > 0 && distance_px(last, pos) > WARP_PX_PER_MS * dt_ms as f32 {
                // 瞬移：只换基准。先于最小采样间隔判定，避免跨间隔瞬移拉高速度。
            } else if dt_ms >= MIN_SPEED_SAMPLE_MS {
                let speed = distance_px(last, pos) * 1000.0 / dt_ms as f32;
                self.cursor_speed += (speed - self.cursor_speed) * SPEED_SMOOTH;
            } else {
                // 同一毫秒里或者挨得太近：基准不动，下一段连着这一段一起量。
                anchor = self.last_cursor;
            }
        }
        self.last_cursor = anchor;
        self.cursor = Some(pos);
    }

    /// 一次按键、点击或滚轮。
    pub fn input_pulse(&mut self, weight: f64) {
        if weight.is_finite() {
            self.activity = (self.activity + weight).clamp(0.0, 1.0);
        }
    }

    /// 前台窗口换了，当前时段到此为止，新的一段从 `now` 起。
    pub fn focus_changed(
        &mut self,
        info: &AppInfo,
        title: &str,
        now: UnixMs,
        out: &mut Vec<Signal>,
    ) {
        // 锁屏、远程断开、离开期间前台怎么变都不是主人在用，不起段；
        // 回来之后靠下一拍的前台事件重新起段，否则不锁屏走开几小时会全记在最后那个窗口上。
        if self.user_gone() {
            return;
        }
        let same_window = self
            .focus
            .as_ref()
            .is_some_and(|f| f.app == info.name && f.title == title && f.category == info.category);
        if same_window {
            return;
        }
        let from = self.focus.as_ref().map(|f| f.category);
        let mut closed_now = self.focus.take();
        if let Some(current) = closed_now.as_mut() {
            // 终点不早于起点：往回拨过的注入事件可以比起点的时刻还早，那样的时段落盘是一条负长度。
            current.end = now.max(current.start);
            // 刚才那段太短：新窗口又回到之前那段同一件事，就把它并回去，否则留着等确认。
            let absorb = current.duration_ms() < MIN_SPAN_MS
                && self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.app == info.name && p.category == info.category);
            if absorb {
                if let Some(pending) = self.pending.as_mut() {
                    pending.end = now.max(pending.end);
                }
                closed_now = None;
            }
        }
        if let Some(current) = closed_now {
            self.confirm(current);
        }
        self.focus = Some(FocusSpan {
            app: info.name.to_string(),
            category: info.category,
            title: title.to_string(),
            start: now,
            end: now,
        });
        if from != Some(info.category) {
            out.push(Signal::FocusCategoryChanged {
                from,
                to: info.category,
            });
        }
    }

    /// 把一段放进待确认位，之前待确认的那段就算定稿。
    fn confirm(&mut self, span: FocusSpan) {
        if let Some(previous) = self.pending.take() {
            self.closed.push_back(previous);
        }
        self.pending = Some(span);
    }

    /// 当前时段已经撑过了最短时长，待确认的那段可以定稿了。
    fn settle(&mut self, now: UnixMs) {
        let long_enough = self
            .focus
            .as_ref()
            .is_some_and(|f| now.0.saturating_sub(f.start.0) >= MIN_SPAN_MS);
        if long_enough && let Some(pending) = self.pending.take() {
            self.closed.push_back(pending);
        }
    }

    /// 用户走开了：进行中的焦点段落定，待确认的那段一并交出去。
    /// 工作累计不在这里清，由 tick 里的休息判定按时间差处理。
    pub fn interrupt(&mut self, now: UnixMs) {
        if let Some(mut current) = self.focus.take() {
            current.end = now.max(current.start);
            self.confirm(current);
        }
        if let Some(pending) = self.pending.take() {
            self.closed.push_back(pending);
        }
    }

    pub fn tick(&mut self, now_mono: MonoMs, now: UnixMs, idle_ms: u64, out: &mut Vec<Signal>) {
        // 时长按真实流逝算，拍与拍的间隔并不固定。
        let dt = self
            .last_tick_at
            .map(|t| now_mono.0.saturating_sub(t.0))
            .unwrap_or(0)
            .min(MAX_DT_MS);
        // 单调时刻倒退时这一拍记零，基准也不往前挪，否则补回来的那一拍会把同一段时间再算一遍。
        if self.last_tick_at.is_none_or(|t| now_mono >= t) {
            self.last_tick_at = Some(now_mono);
        }
        self.idle_ms = idle_ms;
        self.activity *= 0.5_f64.powf(dt as f64 / ACTIVITY_HALF_LIFE_MS);
        self.cursor_speed *= 0.5_f32.powf(dt as f32 / 500.0);
        self.settle(now);

        // 锁屏与远程断开只听会话事件的，空闲时长再怎么变都不改在场状态。
        let away_like = matches!(self.presence, Presence::Locked | Presence::Disconnected);
        if !away_like {
            let wanted = if idle_ms >= AWAY_AFTER_MS {
                Presence::Away
            } else if idle_ms >= IDLE_AFTER_MS {
                Presence::Idle
            } else {
                Presence::Active
            };
            self.set_presence(wanted, now, out);
        }

        // 主人在场、焦点又在工作类目上才算连续工作。发呆与离开都不计，
        // 清零的判定不看焦点在不在：走开超过五分钟同样是休息。
        let working = self.presence == Presence::Active
            && self.focus.as_ref().is_some_and(|f| f.category.is_work());
        if working {
            self.work_ms = self.work_ms.saturating_add(dt);
            self.last_work_at = Some(now);
            let minutes = (self.work_ms / 60_000).min(u64::from(u32::MAX)) as u32;
            let next_count = self.work_streak_announced.saturating_add(1);
            let next_mark = next_count.saturating_mul(WORK_STREAK_STEP_MIN);
            if next_count > self.work_streak_announced && minutes >= next_mark {
                self.work_streak_announced = next_count;
                out.push(Signal::WorkStreak(next_mark));
            }
        } else if let Some(last) = self.last_work_at
            && now.0.saturating_sub(last.0) >= WORK_BREAK_MS
        {
            self.work_ms = 0;
            self.work_streak_announced = 0;
            self.last_work_at = None;
        }
    }

    fn set_presence(&mut self, wanted: Presence, now: UnixMs, out: &mut Vec<Signal>) {
        if wanted == self.presence {
            return;
        }
        let from = self.presence;
        self.presence = wanted;
        self.presence_since = now;
        out.push(Signal::PresenceChanged { from, to: wanted });
        match wanted {
            Presence::Idle | Presence::Away => {
                // 此刻的空闲时长就是距最后一次输入的时间，倒推出来的才是走的时刻。
                self.left_at = Some(UnixMs(now.0.saturating_sub(self.idle_ms)));
                // 判定人已离开，焦点段落定。判定之前那段空闲仍算在使用里，
                // 读长文、看视频不碰键鼠不至于整段不算。
                if wanted == Presence::Away {
                    self.interrupt(now);
                }
            }
            // 回来时空闲时长已经缩成“距回来那一下输入”，拿它倒推只会得到刚刚，所以走的时间要提前记下。
            Presence::Active => {
                if let Some(left) = self.left_at.take() {
                    out.push(Signal::Returned(Box::new(Away { left, back: now })));
                }
            }
            Presence::Locked | Presence::Disconnected => {}
        }
    }

    /// 人不在：锁屏、远程断开，或空闲久到判定离开。
    fn user_gone(&self) -> bool {
        matches!(
            self.presence,
            Presence::Locked | Presence::Disconnected | Presence::Away
        )
    }

    /// 锁屏、断开、睡眠这类硬边界。
    pub fn lifecycle(&mut self, event: Lifecycle, now: UnixMs, out: &mut Vec<Signal>) {
        match event {
            Lifecycle::Boot => out.push(Signal::Booted),
            Lifecycle::Lock => self.hard_away(Presence::Locked, now, out),
            Lifecycle::RemoteDisconnect => self.hard_away(Presence::Disconnected, now, out),
            Lifecycle::Suspend => {
                self.suspended_at = Some(now);
                self.hard_away(Presence::Away, now, out);
            }
            Lifecycle::Resume => {
                // 醒来之后人在不在，交给下一拍按空闲时长判断；这里只报睡了多久。
                if let Some(at) = self.suspended_at.take() {
                    out.push(Signal::Resumed {
                        slept_ms: now.0.saturating_sub(at.0),
                    });
                }
            }
            Lifecycle::Unlock | Lifecycle::RemoteConnect => {
                let from = self.presence;
                // 会话事件直接把人请回来，之前记的“什么时候走的”不再对得上这一次。
                self.left_at = None;
                if from != Presence::Active {
                    // 走的时刻是进入锁屏或断开的那一刻，当时记在 presence_since 里。
                    let left = self.presence_since;
                    self.presence = Presence::Active;
                    self.presence_since = now;
                    out.push(Signal::PresenceChanged {
                        from,
                        to: Presence::Active,
                    });
                    out.push(Signal::Returned(Box::new(Away { left, back: now })));
                }
            }
        }
        out.push(Signal::Session(event));
    }

    fn hard_away(&mut self, to: Presence, now: UnixMs, out: &mut Vec<Signal>) {
        self.interrupt(now);
        let from = self.presence;
        // 人已经不在了，走的时刻沿用最早那一次。锁着屏电脑又睡下去、醒来时系统先锁屏再解锁，
        // 这些后来的边界中间人没有回来过，改写走的时间会把两个小时的晚饭算成十几秒。
        // 取更早的而不是原样保留：往回拨过的注入事件可以比上一次判定还早。
        self.presence_since = if self.user_gone() {
            self.presence_since.min(now)
        } else {
            now
        };
        self.presence = to;
        out.push(Signal::PresenceChanged { from, to });
    }

    fn find_focus_rect(&self) -> Option<Rect> {
        let focus = self.focus.as_ref()?;
        self.windows
            .iter()
            .find(|w| !w.minimized && w.app == focus.app && w.title == focus.title)
            .or_else(|| {
                self.windows
                    .iter()
                    .find(|w| !w.minimized && w.app == focus.app)
            })
            .map(|w| w.rect)
    }

    pub fn snapshot_windows(&mut self, windows: Vec<WindowInfo>) {
        self.windows = windows;
        if let Some(rect) = self.find_focus_rect() {
            self.focus_rect = Some(rect);
        }
    }

    /// 更新前台窗口的屏幕矩形。没带矩形时试着从可见窗口快照里找对应的。
    pub fn set_focus_rect(&mut self, rect: Option<Rect>) {
        self.focus_rect = rect.or_else(|| self.find_focus_rect());
    }

    /// 有没有窗口把某一块显示器整个盖住，不限主屏。
    pub fn has_fullscreen(&self) -> bool {
        self.windows.iter().any(|w| w.fullscreen && !w.minimized)
    }
}

/// 没在工作上这么久就认为休息了：切去了别的类目，或者人发呆、离开。工作累计清零。
const WORK_BREAK_MS: u64 = 5 * 60 * 1000;

/// 两点间的距离，像素。先放宽到 64 位再平方，多屏布局里坐标的正负差再大也不溢出。
fn distance_px(a: Point, b: Point) -> f32 {
    let dx = f64::from(b.x) - f64::from(a.x);
    let dy = f64::from(b.y) - f64::from(a.y);
    dx.hypot(dy) as f32
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod distance_tests {
    use super::*;

    #[test]
    fn distance_px_handles_i32_extremes_without_overflow() {
        let d = distance_px(
            Point::new(i32::MIN, i32::MIN),
            Point::new(i32::MAX, i32::MAX),
        );
        assert!(d.is_finite() && d > 0.0);
    }

    #[test]
    fn cursor_moved_filters_warp_even_above_min_sample_ms() {
        let mut p = Perception::new();
        p.cursor_moved(Point::new(0, 0), MonoMs(10));
        // dt = 10ms >= MIN_SPEED_SAMPLE_MS(8), dist = 5000px > 200 * 10 = 2000px -> 瞬移应被过滤。
        p.cursor_moved(Point::new(5000, 0), MonoMs(20));
        assert_eq!(p.cursor_speed, 0.0);
    }
}
