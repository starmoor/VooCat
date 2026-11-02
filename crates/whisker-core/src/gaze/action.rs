//! 动作配合眼神模式：近距光标迟滞与静止脱敏、动作默认视线与前向轻扫视。

use super::*;

/// 近距光标进入/离开迟滞半径（逻辑像素），避免边界反复抖动。
const NEAR_ENTER_PX: f32 = 380.0;
const NEAR_EXIT_PX: f32 = 480.0;
/// 判定近距光标仍在移动的最小位移阈值（逻辑像素）。
const CURSOR_MOVE_EPS_PX: f32 = 6.0;
/// 近距光标静止超过该时长后脱敏，眼神回到动作与周围环境（毫秒）。
const CURSOR_BORED_MS: u64 = 3800;
/// 行为层或微动作层交给注视状态机的统一覆盖指令。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum GazeOverride {
    /// 交由分段注视状态机自主扫视。
    #[default]
    Auto,
    /// 锁定光标（追鼠标、扑）。
    LockCursor,
    /// 盯向指定屏幕物理坐标（同伴头部、外部目标）。
    Point(Point),
    /// 固定视线向量（如敲键盘看下方、舔毛回头）。
    Fixed(f32, f32),
    /// 暂停注视并回正（睡觉）。
    Suppress,
}

/// 动作模式下停留在默认前向视线的时间范围（毫秒）。
const ACTION_DWELL_MIN_MS: u64 = 1800;
const ACTION_DWELL_MAX_MS: u64 = 4200;
/// 动作模式下偶尔扫一眼活动窗或周围的时间范围（毫秒）。
const ACTION_GLANCE_MIN_MS: u64 = 650;
const ACTION_GLANCE_MAX_MS: u64 = 1500;

/// 注视驱动模式（供调试开关切换）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GazeMode {
    /// 眼神配合当前动作；仅鼠标靠近小猫时短时看过去，远距光标完全忽略。
    #[default]
    Action,
    /// 旧版 55/30/15 分段注视与远距快速光标捕捉（用于调试对比）。
    Cursor,
}

impl GazeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            GazeMode::Action => "action",
            GazeMode::Cursor => "cursor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GazeMode::Action => "配合动作",
            GazeMode::Cursor => "跟随光标",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "action" => Some(GazeMode::Action),
            "cursor" => Some(GazeMode::Cursor),
            _ => None,
        }
    }
}

impl GazeTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            GazeTarget::Rest => "rest",
            GazeTarget::Cursor => "cursor",
            GazeTarget::ActiveWindow => "active_window",
            GazeTarget::Ambient => "ambient",
            GazeTarget::Action => "action",
            GazeTarget::External(_) => "external",
        }
    }
}

impl Gaze {
    pub(super) fn reset_near_cursor(&mut self) {
        self.near_engaged = false;
        self.near_bored = false;
        self.near_last_pos = None;
        self.near_still_since = None;
    }

    /// 动作配合模式的一拍推进：忽略远距与快动光标，仅响应近距活跃光标、动作默认视线与轻度前向扫视。
    pub(super) fn tick_action_mode(&mut self, input: &GazeInput) -> (f32, f32) {
        if !matches!(input.presence, Presence::Active | Presence::Idle) {
            self.reset_near_cursor();
            self.action_initialized = false;
            self.target = GazeTarget::Rest;
            self.current = lerp_pair(self.current, (0.0, 0.0), GAZE_SMOOTH);
            return self.current;
        }

        let s = crate::geom::safe_scale(input.scale);
        if input.input_available
            && input.allow_near_cursor
            && let Some(c) = input.cursor
        {
            let dist =
                (c.x as f32 - input.anchor.x as f32).hypot(c.y as f32 - input.anchor.y as f32);
            let limit = if self.near_engaged {
                NEAR_EXIT_PX * s
            } else {
                NEAR_ENTER_PX * s
            };
            if dist.is_finite() && dist <= limit {
                if !self.near_engaged {
                    self.near_engaged = true;
                    self.near_bored = false;
                    self.near_last_pos = Some(c);
                    self.near_still_since = Some(input.now);
                } else {
                    let moved = self
                        .near_last_pos
                        .map(|p| (c.x as f32 - p.x as f32).hypot(c.y as f32 - p.y as f32))
                        .unwrap_or(f32::INFINITY);
                    if moved > CURSOR_MOVE_EPS_PX * s {
                        self.near_last_pos = Some(c);
                        self.near_still_since = Some(input.now);
                        self.near_bored = false;
                    } else if let Some(since) = self.near_still_since
                        && input.now >= since
                        && input.now.0.saturating_sub(since.0) >= CURSOR_BORED_MS
                    {
                        self.near_bored = true;
                    }
                }
            } else {
                self.reset_near_cursor();
            }
        } else {
            self.reset_near_cursor();
        }

        if self.near_engaged
            && !self.near_bored
            && let Some(cursor) = input.cursor
        {
            self.target = GazeTarget::Cursor;
            self.action_initialized = false;
            let want = look_vector(cursor, input.anchor, s);
            self.current = lerp_pair(self.current, want, GAZE_SNAP_SMOOTH);
            return self.current;
        }

        if let Some(dir) = input.action_default {
            self.target = GazeTarget::Action;
            self.action_initialized = false;
            self.current = lerp_pair(self.current, dir, GAZE_SMOOTH);
            return self.current;
        }

        if !self.action_initialized || self.target == GazeTarget::Cursor || input.now >= self.until
        {
            if !self.action_initialized || self.target != GazeTarget::Action {
                self.target = GazeTarget::Action;
                let dur = self.rand_range(ACTION_DWELL_MIN_MS, ACTION_DWELL_MAX_MS);
                self.until = MonoMs(input.now.0.saturating_add(dur));
            } else {
                let roll = self.next_rand() % 100;
                if roll < 25 && input.active_window.is_some() {
                    self.target = GazeTarget::ActiveWindow;
                    let bx = (self.next_rand() % 1000) as f32 / 1000.0 * 0.4 - 0.2;
                    let by = (self.next_rand() % 1000) as f32 / 1000.0 * 0.4 - 0.2;
                    self.window_bias = (bx, by);
                } else {
                    self.target = GazeTarget::Ambient;
                    let fwd = if input.facing_left { -1.0 } else { 1.0 };
                    let local_x = -0.20 + (self.next_rand() % 1000) as f32 / 1000.0 * 0.85;
                    let rx = (local_x * fwd).clamp(-0.75, 0.75);
                    let ry = -0.32 + (self.next_rand() % 1000) as f32 / 1000.0 * 0.56;
                    self.ambient_dir = (rx, ry);
                }
                let dur = self.rand_range(ACTION_GLANCE_MIN_MS, ACTION_GLANCE_MAX_MS);
                self.until = MonoMs(input.now.0.saturating_add(dur));
            }
            self.action_initialized = true;
        }

        let want = self.resolve_vector(input);
        self.current = lerp_pair(self.current, want, GAZE_SMOOTH);
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action_input(now: u64, cursor: Option<Point>) -> GazeInput {
        GazeInput {
            now: MonoMs(now),
            anchor: Point::new(1000, 600),
            cursor,
            cursor_speed: 0.0,
            active_window: Some(Rect::new(100, 100, 500, 400)),
            presence: Presence::Active,
            override_mode: GazeOverride::Auto,
            input_available: true,
            covering_eyes: false,
            mode: GazeMode::Action,
            scale: 1.0,
            action_default: None,
            allow_near_cursor: true,
            facing_left: false,
        }
    }

    #[test]
    fn action_mode_ignores_far_and_fast_cursor() {
        let mut g = Gaze::new(7);
        for i in 0..400u64 {
            let mut inp = action_input(i * 50, Some(Point::new(200, 200)));
            inp.cursor_speed = 2500.0;
            g.tick(inp);
            assert_ne!(g.target(), GazeTarget::Cursor, "远距高速光标不应吸引视线");
        }
    }

    #[test]
    fn action_mode_near_cursor_hysteresis_and_boredom() {
        let mut g = Gaze::new(9);
        // 430px 介于进入(380)与离开(480)之间，尚未进入时不看光标。
        g.tick(action_input(100, Some(Point::new(1430, 600))));
        assert_ne!(g.target(), GazeTarget::Cursor);

        // 进入 320px（<=380，旧版阈值外），立刻看光标。
        g.tick(action_input(200, Some(Point::new(1320, 600))));
        assert_eq!(g.target(), GazeTarget::Cursor);

        // 退到 430px（<=480）因迟滞继续保持看光标。
        g.tick(action_input(300, Some(Point::new(1430, 600))));
        assert_eq!(g.target(), GazeTarget::Cursor);

        // 静止超过 3800ms 后脱敏。
        g.tick(action_input(4200, Some(Point::new(1430, 600))));
        assert_ne!(g.target(), GazeTarget::Cursor);

        // 稍微晃动超过 6px 重新吸引视线（442px <= 480）。
        g.tick(action_input(4300, Some(Point::new(1442, 600))));
        assert_eq!(g.target(), GazeTarget::Cursor);

        // 拉远超过 480px（520px）立刻脱离。
        g.tick(action_input(4400, Some(Point::new(1520, 600))));
        assert_ne!(g.target(), GazeTarget::Cursor);
    }

    #[test]
    fn action_mode_point_override_beats_near_cursor_and_uses_default_dir() {
        let mut g = Gaze::new(13);
        let jump_pt = Point::new(700, 400);
        let mut inp = action_input(100, Some(Point::new(1050, 600)));
        inp.override_mode = GazeOverride::Point(jump_pt);
        let v = g.tick(inp);
        assert_eq!(g.target(), GazeTarget::External(jump_pt));
        assert!(v.0 < -0.5, "起跳目标在左侧，应迅速看向左侧：{v:?}");

        let mut def_inp = action_input(200, Some(Point::new(1050, 600)));
        def_inp.allow_near_cursor = false;
        def_inp.action_default = Some((-0.6, 0.2));
        g.tick(def_inp);
        assert_eq!(g.target(), GazeTarget::Action);
    }

    #[test]
    fn gaze_mode_parse_round_trip() {
        assert_eq!(GazeMode::parse("action"), Some(GazeMode::Action));
        assert_eq!(GazeMode::parse("CURSOR"), Some(GazeMode::Cursor));
        assert_eq!(GazeMode::parse("auto"), None);
    }
}
