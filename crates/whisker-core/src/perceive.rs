//! 感知状态机：把传感器事件攒成“现在是什么情况”。光标、输入活跃度、焦点时段、在场状态、电源。
//! 只做轻量推断，不决定行为；行为层通过 `Perception` 与 `Signal` 读结论。
//! 子模块导航：公共数据模型 `types`；焦点时段、在场推演与会话生命周期状态迁移 `state`；单元测试 `tests`。

use std::collections::VecDeque;

use crate::{
    apps::{AppInfo, Category},
    geom::{Point, Rect},
    time::{MonoMs, UnixMs},
};

mod state;
mod types;

pub use self::types::{Away, FocusSpan, Lifecycle, MouseKind, Presence, Signal, WindowInfo};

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
