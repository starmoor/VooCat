//! 分段注视与输密码捂眼状态机：控制视线节奏、多目标权重、快速光标捕捉，以及密码框聚焦时的捂眼与偷瞄。

use crate::{
    behavior::GazeOverride,
    geom::{Point, Rect},
    perceive::Presence,
    time::MonoMs,
};

mod action;
pub use action::GazeMode;

/// 视线归一化的距离，超过这么远就盯到头。
const GAZE_RANGE_X: f32 = 260.0;
const GAZE_RANGE_Y: f32 = 200.0;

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

/// 抬爪捂眼的过渡时长，毫秒。
const COVER_RAISE_MS: u64 = 180;
/// 密码框失焦后从爪缝偷瞄的时长，毫秒。
const PEEK_DURATION_MS: u64 = 900;
/// 偷瞄完放下爪子的时长，毫秒。
const LOWER_DURATION_MS: u64 = 260;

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
            self.current = (x, y);
            return self.current;
        }

        // 2. 显式外部目标（铭牌等）优先于行为层的同伴坐标与跳跃落点覆盖。
        if let Some(point) = self.external.or(match input.override_mode {
            GazeOverride::Point(point) => Some(point),
            _ => None,
        }) {
            self.reset_near_cursor();
            self.action_initialized = false;
            self.target = GazeTarget::External(point);
            let want = look_vector(point, input.anchor);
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
                let want = look_vector(cursor, input.anchor);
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
            && input.cursor_speed >= FAST_CURSOR_SPEED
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
            let want = look_vector(cursor, input.anchor);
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

    fn transition(&mut self, input: &GazeInput) {
        if self.target != GazeTarget::Rest {
            // 刚看完一段，歇一下。
            self.target = GazeTarget::Rest;
            let gap = match input.presence {
                Presence::Active => self.rand_range(ACTIVE_GAP_MIN_MS, ACTIVE_GAP_MAX_MS),
                _ => self.rand_range(IDLE_GAP_MIN_MS, IDLE_GAP_MAX_MS),
            };
            self.until = MonoMs(input.now.0.saturating_add(gap));
            return;
        }

        // 停顿结束，挑下一个注视目标。权重：光标 55%、活动窗口 30%、随便看 15%。
        let has_cursor = input.input_available && input.cursor.is_some();
        let has_window = input.active_window.is_some();
        let roll = self.next_rand() % 100;
        self.target = if roll < 55 {
            if has_cursor {
                GazeTarget::Cursor
            } else if has_window {
                GazeTarget::ActiveWindow
            } else {
                GazeTarget::Ambient
            }
        } else if roll < 85 {
            if has_window {
                GazeTarget::ActiveWindow
            } else if has_cursor {
                GazeTarget::Cursor
            } else {
                GazeTarget::Ambient
            }
        } else {
            GazeTarget::Ambient
        };

        if self.target == GazeTarget::Ambient {
            let rx = (self.next_rand() % 1000) as f32 / 1000.0 * 1.7 - 0.85;
            let ry = (self.next_rand() % 1000) as f32 / 1000.0 * 1.0 - 0.55;
            self.ambient_dir = (rx, ry);
        } else if self.target == GazeTarget::ActiveWindow {
            let bx = (self.next_rand() % 1000) as f32 / 1000.0 * 0.5 - 0.25;
            let by = (self.next_rand() % 1000) as f32 / 1000.0 * 0.5 - 0.25;
            self.window_bias = (bx, by);
        }

        let dur = match input.presence {
            Presence::Active => self.rand_range(FIXATION_MIN_MS, FIXATION_MAX_MS),
            _ => self.rand_range(IDLE_FIXATION_MIN_MS, IDLE_FIXATION_MAX_MS),
        };
        self.until = MonoMs(input.now.0.saturating_add(dur));
    }

    fn resolve_vector(&self, input: &GazeInput) -> (f32, f32) {
        match self.target {
            GazeTarget::Rest => (0.0, 0.0),
            GazeTarget::Cursor => input
                .cursor
                .map(|c| look_vector(c, input.anchor))
                .unwrap_or((0.0, 0.0)),
            GazeTarget::ActiveWindow => input
                .active_window
                .map(|r| {
                    let cx =
                        r.x.saturating_add(r.w / 2)
                            .saturating_add((r.w as f32 * self.window_bias.0) as i32);
                    let cy =
                        r.y.saturating_add(r.h / 2)
                            .saturating_add((r.h as f32 * self.window_bias.1) as i32);
                    look_vector(Point::new(cx, cy), input.anchor)
                })
                .unwrap_or((0.0, 0.0)),
            GazeTarget::Ambient => self.ambient_dir,
            GazeTarget::Action => {
                let fwd = if input.facing_left { -0.18 } else { 0.18 };
                (fwd, 0.0)
            }
            GazeTarget::External(p) => look_vector(p, input.anchor),
        }
    }

    fn rand_range(&mut self, min: u64, max: u64) -> u64 {
        let span = max.saturating_sub(min).saturating_add(1);
        min + (self.next_rand() % span)
    }

    fn next_rand(&mut self) -> u64 {
        crate::xorshift64(&mut self.rng)
    }
}

/// 输密码捂眼的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoverPhase {
    /// 正常，没捂眼。
    #[default]
    Off,
    /// 密码框聚焦中，双前爪捂住眼睛。
    Covering,
    /// 密码框失焦，从爪缝里偷瞄一眼。
    Peeking,
    /// 偷瞄完放下爪子。
    Lowering,
}

impl CoverPhase {
    pub fn label(self) -> &'static str {
        match self {
            CoverPhase::Off => "正常",
            CoverPhase::Covering => "捂眼",
            CoverPhase::Peeking => "偷瞄",
            CoverPhase::Lowering => "放下爪子",
        }
    }
}

/// 输密码捂眼状态机。
#[derive(Debug, Clone, Default)]
pub struct EyeCover {
    phase: CoverPhase,
    started: MonoMs,
    until: MonoMs,
    /// 进入 `Covering` 时的起始捂眼程度，避免偷瞄或放爪途中再次聚焦密码框时前爪闪回底部。
    from_cover: f32,
    raise_ms: u64,
}

impl EyeCover {
    pub fn new() -> EyeCover {
        EyeCover::default()
    }

    pub fn phase(&self) -> CoverPhase {
        self.phase
    }

    /// 是否正处于捂眼、偷瞄或放下爪子的过程里。期间暂停活动与说话。
    pub fn is_active(&self) -> bool {
        self.phase != CoverPhase::Off
    }

    /// 是否正双爪捂着眼（注视暂停）。
    pub fn is_covering(&self) -> bool {
        self.phase == CoverPhase::Covering
    }

    /// 是否需要高帧率播放抬爪、偷瞄或放爪过渡。
    pub fn is_animating(&self, now: MonoMs) -> bool {
        match self.phase {
            CoverPhase::Off => false,
            CoverPhase::Covering => now.0.saturating_sub(self.started.0) < self.raise_ms,
            CoverPhase::Peeking | CoverPhase::Lowering => true,
        }
    }

    /// 收到密码框焦点变化。返回 `true` 表示刚刚从正常状态进入捂眼，调用方应停下当前活动并收起气泡。
    /// `suppressed` 为真（睡觉、被拎起、下落）时忽略重新抬爪（含 `Peeking`/`Lowering` 阶段）。
    pub fn set_password_focus(&mut self, focused: bool, suppressed: bool, now: MonoMs) -> bool {
        if focused {
            if suppressed {
                return false;
            }
            let newly_entered = self.phase == CoverPhase::Off;
            if self.phase != CoverPhase::Covering {
                let start_cover = self.pose_values(now).0;
                let remaining = (1.0 - start_cover).clamp(0.15, 1.0);
                self.from_cover = start_cover;
                self.raise_ms = ((COVER_RAISE_MS as f32 * remaining).round() as u64).max(1);
                self.phase = CoverPhase::Covering;
                self.started = now;
                self.until = now;
            }
            newly_entered
        } else {
            if self.phase == CoverPhase::Covering {
                self.phase = CoverPhase::Peeking;
                self.started = now;
                self.until = MonoMs(now.0.saturating_add(PEEK_DURATION_MS));
            }
            false
        }
    }

    /// 推进偷瞄与放下爪子的定时阶段。
    pub fn tick(&mut self, now: MonoMs) {
        match self.phase {
            CoverPhase::Peeking if now >= self.until => {
                self.phase = CoverPhase::Lowering;
                self.started = now;
                self.until = MonoMs(now.0.saturating_add(LOWER_DURATION_MS));
            }
            CoverPhase::Lowering if now >= self.until => {
                self.phase = CoverPhase::Off;
            }
            _ => {}
        }
    }

    /// 这一刻姿态里的 `(cover_eyes, cover_peek)`，各取 0 到 1。
    pub fn pose_values(&self, now: MonoMs) -> (f32, f32) {
        match self.phase {
            CoverPhase::Off => (0.0, 0.0),
            CoverPhase::Covering => {
                let span = self.raise_ms.max(1) as f32;
                let t = (now.0.saturating_sub(self.started.0) as f32 / span).clamp(0.0, 1.0);
                (self.from_cover + (1.0 - self.from_cover) * t, 0.0)
            }
            CoverPhase::Peeking => (0.68, 1.0),
            CoverPhase::Lowering => {
                let t = (now.0.saturating_sub(self.started.0) as f32 / LOWER_DURATION_MS as f32)
                    .clamp(0.0, 1.0);
                (0.68 * (1.0 - t), 1.0 - t)
            }
        }
    }
}

fn look_vector(target: Point, anchor: Point) -> (f32, f32) {
    let dx = target.x as f32 - anchor.x as f32;
    let dy = target.y as f32 - anchor.y as f32;
    (
        (dx / GAZE_RANGE_X).clamp(-1.0, 1.0),
        (dy / GAZE_RANGE_Y).clamp(-1.0, 1.0),
    )
}

fn lerp_pair(from: (f32, f32), to: (f32, f32), alpha: f32) -> (f32, f32) {
    (
        from.0 + (to.0 - from.0) * alpha,
        from.1 + (to.1 - from.1) * alpha,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::Behavior;

    fn base_input(now: u64) -> GazeInput {
        GazeInput {
            now: MonoMs(now),
            anchor: Point::new(1500, 900),
            cursor: Some(Point::new(800, 500)),
            cursor_speed: 0.0,
            active_window: Some(Rect::new(100, 100, 900, 600)),
            presence: Presence::Active,
            override_mode: GazeOverride::Auto,
            input_available: true,
            covering_eyes: false,
            mode: GazeMode::Cursor,
            scale: 1.0,
            action_default: None,
            allow_near_cursor: true,
            facing_left: false,
        }
    }

    #[test]
    fn active_and_idle_duty_cycles_and_target_weights_match_spec() {
        // 离线回放 10 分钟（600 秒，每拍 50ms），验证注视时间占比与各目标权重落在实际范围内。
        let step_ms = 50u64;
        let total_steps = 600_000 / step_ms;

        let mut active_gaze = Gaze::new(42);
        let (mut rest, mut cursor, mut window, mut ambient) = (0u64, 0u64, 0u64, 0u64);
        let mut active_fixation_lens = Vec::new();
        let mut active_gap_lens = Vec::new();
        let mut cur_state_start = 0u64;
        let mut prev_looking = false;

        for i in 0..total_steps {
            let now = i * step_ms;
            active_gaze.tick(base_input(now));
            let t = active_gaze.target();
            let looking = t != GazeTarget::Rest;
            if i > 0 && looking != prev_looking {
                let len = now - cur_state_start;
                if prev_looking {
                    active_fixation_lens.push(len);
                } else {
                    active_gap_lens.push(len);
                }
                cur_state_start = now;
            }
            prev_looking = looking;
            match t {
                GazeTarget::Rest => rest += 1,
                GazeTarget::Cursor => cursor += 1,
                GazeTarget::ActiveWindow => window += 1,
                GazeTarget::Ambient => ambient += 1,
                GazeTarget::Action => {}
                GazeTarget::External(_) => unreachable!(),
            }
        }

        let looking = cursor + window + ambient;
        let look_ratio = looking as f64 / total_steps as f64;
        assert!(
            (0.62..=0.78).contains(&look_ratio),
            "活跃时注视占比应约 70%，实测 {:.1}% (rest={rest}, looking={looking})",
            look_ratio * 100.0
        );
        let cursor_share = cursor as f64 / looking as f64;
        let window_share = window as f64 / looking as f64;
        let ambient_share = ambient as f64 / looking as f64;
        assert!(
            cursor_share > 0.50 && cursor_share < 0.65,
            "光标占比应 >50%，实测 {:.1}%",
            cursor_share * 100.0
        );
        assert!(
            (0.22..=0.38).contains(&window_share),
            "活动窗口占比应约 30%，实测 {:.1}%",
            window_share * 100.0
        );
        assert!(
            (0.08..=0.22).contains(&ambient_share),
            "随机扫视占比应约 15%，实测 {:.1}%",
            ambient_share * 100.0
        );
        // 每次注视 0.6 到 3 秒，停顿不到 1 秒（允许 50ms 步长量化误差）。
        for len in active_fixation_lens {
            assert!(
                (FIXATION_MIN_MS..=FIXATION_MAX_MS + step_ms).contains(&len),
                "注视时长越界：{len}ms"
            );
        }
        for len in active_gap_lens {
            assert!(len <= 1000 + step_ms, "活跃停顿应不到 1 秒，实测 {len}ms");
        }

        // 发呆时约 30% 的时间在看。
        let mut idle_gaze = Gaze::new(99);
        let mut idle_looking = 0u64;
        for i in 0..total_steps {
            let mut input = base_input(i * step_ms);
            input.presence = Presence::Idle;
            idle_gaze.tick(input);
            if idle_gaze.target() != GazeTarget::Rest {
                idle_looking += 1;
            }
        }
        let idle_ratio = idle_looking as f64 / total_steps as f64;
        assert!(
            (0.22..=0.38).contains(&idle_ratio),
            "发呆时注视占比应约 30%，实测 {:.1}%",
            idle_ratio * 100.0
        );
    }

    #[test]
    fn fast_cursor_immediately_snaps_gaze_to_cursor() {
        let mut g = Gaze::new(7);
        // 停顿中光标突然快动，立刻切到看光标。
        let mut input = base_input(0);
        input.cursor_speed = FAST_CURSOR_SPEED + 100.0;
        let vec = g.tick(input);
        assert_eq!(g.target(), GazeTarget::Cursor);
        assert!(vec.0 < -0.5, "光标在左边，眼神应立刻向左：{vec:?}");
    }

    #[test]
    fn chase_pounce_type_sleep_and_external_override_gaze() {
        let mut g = Gaze::new(5);

        // ChaseCursor 锁死光标。
        let mut chase = base_input(100);
        chase.override_mode = Behavior::ChaseCursor.base_gaze_override();
        g.tick(chase);
        assert_eq!(g.target(), GazeTarget::Cursor);

        // Pounce 锁死光标。
        let mut pounce = base_input(200);
        pounce.override_mode = Behavior::Pounce.base_gaze_override();
        g.tick(pounce);
        assert_eq!(g.target(), GazeTarget::Cursor);

        // Type 看向键盘。
        let mut typing = base_input(300);
        typing.override_mode = Behavior::Type.base_gaze_override();
        assert_eq!(g.tick(typing), (0.0, 0.55));

        // Sleep 闭眼回正。
        let mut sleep = base_input(400);
        sleep.override_mode = Behavior::Sleep.base_gaze_override();
        assert_eq!(g.tick(sleep), (0.0, 0.0));
        assert_eq!(g.target(), GazeTarget::Rest);

        // 外部目标（铭牌 / 另一只猫）接口生效。
        let target = Point::new(1900, 900);
        g.set_external(Some(target));
        let vec = g.tick(base_input(500));
        assert_eq!(g.target(), GazeTarget::External(target));
        assert!(vec.0 > 0.3, "外部目标在右边：{vec:?}");
        g.set_external(None);
    }

    #[test]
    fn eye_cover_covers_peeks_lowers_and_never_wakes_sleeping_cat() {
        let mut cover = EyeCover::new();
        // 睡着的猫不叫醒。
        assert!(!cover.set_password_focus(true, true, MonoMs(100)));
        assert_eq!(cover.phase(), CoverPhase::Off);

        // 醒着时进入捂眼。
        assert!(cover.set_password_focus(true, false, MonoMs(1000)));
        assert_eq!(cover.phase(), CoverPhase::Covering);
        assert!(cover.is_active());
        assert!(cover.is_covering());
        assert_eq!(cover.pose_values(MonoMs(1000 + COVER_RAISE_MS)), (1.0, 0.0));

        // 失焦后先偷瞄一眼，再放下爪子回到正常。
        cover.set_password_focus(false, false, MonoMs(2000));
        assert_eq!(cover.phase(), CoverPhase::Peeking);
        assert!(cover.is_active());
        assert!(!cover.is_covering());
        let (c, p) = cover.pose_values(MonoMs(2200));
        assert!(c > 0.5 && p == 1.0);

        // 偷瞄途中再次聚焦密码框，前爪从当前高度顺滑抬回 1.0，不闪回 0.0。
        cover.set_password_focus(true, false, MonoMs(2300));
        assert_eq!(cover.phase(), CoverPhase::Covering);
        let (re_cover, re_peek) = cover.pose_values(MonoMs(2300));
        assert!(re_cover >= 0.65 && re_peek == 0.0, "不应闪回 0：{re_cover}");
        assert_eq!(cover.pose_values(MonoMs(2500)), (1.0, 0.0));

        // 再次失焦走完偷瞄与放爪流程。
        cover.set_password_focus(false, false, MonoMs(2600));
        assert_eq!(cover.phase(), CoverPhase::Peeking);
        cover.tick(MonoMs(2600 + PEEK_DURATION_MS));
        assert_eq!(cover.phase(), CoverPhase::Lowering);

        cover.tick(MonoMs(2600 + PEEK_DURATION_MS + LOWER_DURATION_MS));
        assert_eq!(cover.phase(), CoverPhase::Off);
        assert!(!cover.is_active());
        assert_eq!(cover.pose_values(MonoMs(4000)), (0.0, 0.0));
    }
}
