//! 分段注视与输密码捂眼状态机：控制视线节奏、多目标权重、快速光标捕捉，以及密码框聚焦时的捂眼与偷瞄。
//! 子模块导航：动作配合眼神 `action`、输密码捂眼与偷瞄 `cover`、目标切换与向量求解 `select`。

use crate::{
    geom::{Point, Rect},
    perceive::Presence,
    time::MonoMs,
};

mod action;
mod cover;
mod select;
pub use action::{GazeMode, GazeOverride};
pub use cover::{CoverPhase, EyeCover};
use select::{lerp_pair, look_vector};

/// 视线归一化的距离，超过这么远就盯到头（配合动作模式 380–480px 近距盯鼠区间，避免过早贴死眼角）。
const GAZE_RANGE_X: f32 = 320.0;
const GAZE_RANGE_Y: f32 = 240.0;

/// 单次注视时长范围：0.6 到 3 秒。
const FIXATION_MIN_MS: u64 = 600;
const FIXATION_MAX_MS: u64 = 3000;
/// 主人活跃时两段注视之间的停顿：不到 1 秒（均值 750ms，配合 1800ms 均值注视约 70.6% 在看）。
const ACTIVE_GAP_MIN_MS: u64 = 550;
const ACTIVE_GAP_MAX_MS: u64 = 950;
/// 主人发呆时的注视与停顿（均值 1200ms 看 / 2800ms 停，约 30% 在看）。
const IDLE_FIXATION_MIN_MS: u64 = 600;
const IDLE_FIXATION_MAX_MS: u64 = 1800;
const IDLE_GAP_MIN_MS: u64 = 2200;
const IDLE_GAP_MAX_MS: u64 = 3400;

/// 光标突然快动时立刻看过去的阈值，像素每秒。
const FAST_CURSOR_SPEED: f32 = 420.0;
/// 快速光标捕捉的冷却时间，避免连续甩鼠标时每帧重置注视计时。
const SNAP_COOLDOWN_MS: u64 = 400;
/// 正常切换注视目标时的眼神平滑系数。
const GAZE_SMOOTH: f32 = 0.42;
/// 追鼠标、扑或快动捕捉时的快速平滑系数。
const GAZE_SNAP_SMOOTH: f32 = 0.78;

/// 猫此刻正在注视的目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GazeTarget {
    /// 停顿中，眼神回到前方。
    Rest,
    /// 看光标。
    Cursor,
    /// 看当前活动窗口。
    ActiveWindow,
    /// 随便扫一眼周围。
    Ambient,
    /// 跟随当前动作的自然视线。
    Action,
    /// 外部指定的注视目标，比如开箱铭牌、R7 的另一只猫或跳跃落点。
    External(Point),
}

/// 一帧里注视状态机需要的上下文。
#[derive(Debug, Clone, Copy)]
pub struct GazeInput {
    pub now: MonoMs,
    pub anchor: Point,
    pub cursor: Option<Point>,
    pub cursor_speed: f32,
    pub active_window: Option<Rect>,
    pub presence: Presence,
    pub override_mode: GazeOverride,
    pub input_available: bool,
    pub covering_eyes: bool,
    pub mode: GazeMode,
    pub scale: f32,
    pub action_default: Option<(f32, f32)>,
    pub allow_near_cursor: bool,
    pub facing_left: bool,
}

#[derive(Debug, Clone)]
pub struct Gaze {
    rng: u64,
    target: GazeTarget,
    until: MonoMs,
    /// 选中 `Ambient` 时随机挑出的眼神方向。
    ambient_dir: (f32, f32),
    /// 选中 `ActiveWindow` 时在窗口内的相对落点（-0.25..0.25）。
    window_bias: (f32, f32),
    /// 当前平滑后的视线方向，屏幕坐标语义。
    current: (f32, f32),
    /// 外部指定的注视目标，优先级高于随机分段注视。
    external: Option<Point>,
    snap_cooldown_until: MonoMs,
    initialized: bool,
    action_initialized: bool,
    near_engaged: bool,
    near_bored: bool,
    near_last_pos: Option<Point>,
    near_still_since: Option<MonoMs>,
}

impl Gaze {
    pub fn new(seed: u64) -> Gaze {
        Gaze {
            rng: (seed ^ 0x517C_C1B7_2722_0A95) | 1,
            target: GazeTarget::Rest,
            until: MonoMs(0),
            ambient_dir: (0.0, 0.0),
            window_bias: (0.0, 0.0),
            current: (0.0, 0.0),
            external: None,
            snap_cooldown_until: MonoMs(0),
            initialized: false,
            action_initialized: false,
            near_engaged: false,
            near_bored: false,
            near_last_pos: None,
            near_still_since: None,
        }
    }

    /// 设定或清除外部注视目标（如开箱铭牌、R7 另一只猫）。
    pub fn set_external(&mut self, target: Option<Point>) {
        self.external = target;
        if target.is_none() && matches!(self.target, GazeTarget::External(_)) {
            self.target = GazeTarget::Rest;
            self.initialized = false;
        }
    }

    pub fn external(&self) -> Option<Point> {
        self.external
    }

    /// 此刻注视的目标种类。
    pub fn target(&self) -> GazeTarget {
        self.target
    }

    /// 当前视线方向，各分量 -1 到 1。
    pub fn current(&self) -> (f32, f32) {
        self.current
    }

    /// 推进一拍并返回新的视线方向。
    pub fn tick(&mut self, input: GazeInput) -> (f32, f32) {
        // 1. 捂眼、抑制或固定视线：暂停分段注视。
        if input.covering_eyes || matches!(input.override_mode, GazeOverride::Suppress) {
            self.reset_near_cursor();
            self.action_initialized = false;
            self.target = GazeTarget::Rest;
            self.current = (0.0, 0.0);
            return self.current;
        }
        if let GazeOverride::Fixed(x, y) = input.override_mode {
            self.reset_near_cursor();
            self.action_initialized = false;
            self.target = if input.mode == GazeMode::Action {
                GazeTarget::Action
            } else {
                GazeTarget::Rest
            };
            let fx = if x.is_finite() {
                x.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let fy = if y.is_finite() {
                y.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.current = (fx, fy);
            return self.current;
        }
        let scale = crate::geom::safe_scale(input.scale);

        // 2. 显式外部目标（铭牌等）优先于行为层的同伴坐标与跳跃落点覆盖。
        if let Some(point) = self.external.or(match input.override_mode {
            GazeOverride::Point(point) => Some(point),
            _ => None,
        }) {
            self.reset_near_cursor();
            self.action_initialized = false;
            self.target = GazeTarget::External(point);
            let want = look_vector(point, input.anchor, scale);
            let smooth = if input.mode == GazeMode::Action {
                GAZE_SNAP_SMOOTH
            } else {
                GAZE_SMOOTH
            };
            self.current = lerp_pair(self.current, want, smooth);
            return self.current;
        }
        if matches!(self.target, GazeTarget::External(_)) {
            self.target = GazeTarget::Rest;
            self.initialized = false;
            self.action_initialized = false;
        }

        // 3. 追鼠标与扑：视线锁死光标。
        if matches!(input.override_mode, GazeOverride::LockCursor) {
            if let Some(cursor) = input.cursor {
                self.target = GazeTarget::Cursor;
                let want = look_vector(cursor, input.anchor, scale);
                self.current = lerp_pair(self.current, want, GAZE_SNAP_SMOOTH);
                return self.current;
            }
            self.target = GazeTarget::Rest;
            self.current = lerp_pair(self.current, (0.0, 0.0), GAZE_SMOOTH);
            return self.current;
        }

        if input.mode == GazeMode::Action {
            return self.tick_action_mode(&input);
        }
        self.action_initialized = false;
        if self.target == GazeTarget::Action {
            self.target = GazeTarget::Rest;
            self.initialized = false;
        }

        // 4. 光标突然快动：立刻看过去。
        let fast_cursor = input.input_available
            && input.cursor_speed >= FAST_CURSOR_SPEED * scale
            && matches!(input.presence, Presence::Active | Presence::Idle);
        if fast_cursor
            && let Some(cursor) = input.cursor
            && self.target != GazeTarget::Cursor
            && input.now >= self.snap_cooldown_until
        {
            self.target = GazeTarget::Cursor;
            let dur = self.rand_range(FIXATION_MIN_MS, FIXATION_MAX_MS);
            self.until = MonoMs(input.now.0.saturating_add(dur));
            self.snap_cooldown_until = MonoMs(input.now.0.saturating_add(SNAP_COOLDOWN_MS));
            self.initialized = true;
            let want = look_vector(cursor, input.anchor, scale);
            self.current = lerp_pair(self.current, want, GAZE_SNAP_SMOOTH);
            return self.current;
        }

        // 5. 离开、锁屏、远程断开：不再主动扫视，眼神回正。
        if !matches!(input.presence, Presence::Active | Presence::Idle) {
            self.target = GazeTarget::Rest;
            self.current = lerp_pair(self.current, (0.0, 0.0), GAZE_SMOOTH);
            return self.current;
        }

        // 6. 常规分段注视状态机。
        if !self.initialized || input.now >= self.until {
            self.initialized = true;
            self.transition(&input);
        }

        let want = self.resolve_vector(&input);
        self.current = lerp_pair(self.current, want, GAZE_SMOOTH);
        self.current
    }
}

#[cfg(test)]
mod tests;
