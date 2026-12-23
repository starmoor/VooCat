//! 可拨动桌面毛线球物理状态机（ID-49）：工作区地面摩擦减速滚动、左右边缘弹性反弹、鼠标靠近拨动、猫追逐伸爪拍击再加速与安全互斥退场。

use crate::{affect::AffectChannel, event::YarnCommand};

use super::*;

/// 毛线球半径（逻辑像素，与 `RollingYarnStyle` 默认半径一致）。
pub const YARN_RADIUS_PX: f32 = 15.0;
/// 地面滚动摩擦减速度（逻辑像素/秒²）。
pub const YARN_FRICTION_PX_S2: f32 = 220.0;
/// 水平速度上限（逻辑像素/秒），亦用于归一化到 `-1.0..=1.0`。
pub const YARN_MAX_SPEED_PX_S: f32 = 640.0;
/// 生成毛线球时的默认轻推初速度（逻辑像素/秒）。
pub const YARN_DEFAULT_SPAWN_VX: f32 = 210.0;
/// 未显式指定速度时 `Flick` 的默认拨动初速度（逻辑像素/秒）。
pub const YARN_DEFAULT_FLICK_VX: f32 = 360.0;
/// 碰工作区左右边缘的水平弹性恢复系数。
pub const YARN_EDGE_RESTITUTION: f32 = 0.74;
/// 低于该速度（逻辑像素/秒）即视为静止并归零。
pub const YARN_STOP_EPS_PX_S: f32 = 12.0;
/// 球静止超时后自动收起的等待时长（毫秒）。
pub const YARN_IDLE_TIMEOUT_MS: u64 = 6_000;
/// 单次玩球累计拍击回合上限，达到后满足收尾。
pub const YARN_MAX_BATS: u8 = 6;
/// 单次玩球最大持续时长（毫秒）。
pub const YARN_MAX_DURATION_MS: u64 = 45_000;
/// 猫伸爪拍击毛线球的有效逻辑距离（逻辑像素）。
pub const YARN_BAT_RANGE_PX: f32 = 96.0;
/// 猫两次拍击毛线球之间的最小冷却（毫秒）。
pub const YARN_BAT_COOLDOWN_MS: u64 = 900;
/// 鼠标靠近拨动毛线球的触发半径（逻辑像素）。
pub const YARN_CURSOR_FLICK_RANGE_PX: f32 = 42.0;
/// 鼠标连续拨动冷却（毫秒）。
const YARN_CURSOR_FLICK_COOLDOWN_MS: u64 = 450;
/// 毛线球在猫体中线附近滚动时的转身死区（逻辑像素），避免球滚过脚边时反复翻转身体。
const YARN_TURN_DEADZONE_PX: f32 = 20.0;
/// 玩毛线球期间两次左右转身之间的最小冷却（毫秒），确保前一次 2.5D 转身自然舒展完成。
const YARN_TURN_COOLDOWN_MS: u64 = 480;
/// 垂直弹跳重力加速度（逻辑像素/秒²）。
const YARN_GRAVITY_PX_S2: f32 = 980.0;
/// 猫窗（192×288 逻辑安全可见区）内毛线球允许滚动的最小相对逻辑 X（ID-85）。
pub const YARN_LOCAL_MIN_X: f32 = 32.0;
/// 猫窗（192×288 逻辑安全可见区）内毛线球允许滚动的最大相对逻辑 X（ID-85）。
pub const YARN_LOCAL_MAX_X: f32 = 160.0;

/// 供渲染层（`draw_rolling_yarn_ball`）与控制面直连的只读毛线球视觉与物理状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YarnVisualState {
    /// 毛线球中心 X 坐标（工作区逻辑像素）。
    pub x: f32,
    /// 毛线球中心 Y 坐标（工作区逻辑像素）。
    pub y: f32,
    /// 水平滚动速度（逻辑像素/秒；正向右，负向左）。
    pub vx: f32,
    /// 累计滚转角（弧度；正值顺时针向右滚，负值逆时针向左滚）。
    pub spin_rad: f32,
    /// 球底离地弹跳高度（逻辑像素，`>= 0.0`）。
    pub bounce_height: f32,
    /// 落地弹跳微压扁系数（`0.0..=1.0`）。
    pub bounce_squash: f32,
    /// 毛线球是否处于活跃状态。
    pub active: bool,
    /// 本次会话累计猫爪拍击次数。
    pub bat_count: u8,
    /// 本次会话累计边界反弹次数。
    pub bounce_count: u8,
}

impl YarnVisualState {
    /// 将水平速度归一化至 `-1.0..=1.0`，可直接传给 `RollingYarnStyle::with_velocity`。
    pub fn normalized_vx(self) -> f32 {
        if !self.vx.is_finite() {
            return 0.0;
        }
        (self.vx / YARN_MAX_SPEED_PX_S).clamp(-1.0, 1.0)
    }
}

/// `World` 内部持有的可拨动毛线球物理状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct YarnBallState {
    active: bool,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    spin_rad: f32,
    bounce_height: f32,
    bounce_squash: f32,
    elapsed_ms: u64,
    idle_ms: u64,
    bat_count: u8,
    bounce_count: u8,
    bat_cooldown_ms: u64,
    cursor_flick_cooldown_ms: u64,
    turn_cooldown_ms: u64,
    last_cursor_x: Option<f32>,
    owns_look: bool,
}

impl YarnBallState {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            spin_rad: 0.0,
            bounce_height: 0.0,
            bounce_squash: 0.0,
            elapsed_ms: 0,
            idle_ms: 0,
            bat_count: 0,
            bounce_count: 0,
            bat_cooldown_ms: 0,
            cursor_flick_cooldown_ms: 0,
            turn_cooldown_ms: 0,
            last_cursor_x: None,
            owns_look: false,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    fn snapshot(&self) -> Option<YarnVisualState> {
        if !self.active {
            return None;
        }
        Some(YarnVisualState {
            x: self.x,
            y: self.y,
            vx: self.vx,
            spin_rad: self.spin_rad,
            bounce_height: self.bounce_height,
            bounce_squash: self.bounce_squash,
            active: true,
            bat_count: self.bat_count,
            bounce_count: self.bounce_count,
        })
    }

    fn reset(&mut self) {
        self.active = false;
        self.vx = 0.0;
        self.vy = 0.0;
        self.bounce_height = 0.0;
        self.bounce_squash = 0.0;
        self.elapsed_ms = 0;
        self.idle_ms = 0;
        self.bat_cooldown_ms = 0;
        self.cursor_flick_cooldown_ms = 0;
        self.turn_cooldown_ms = 0;
        self.last_cursor_x = None;
        self.owns_look = false;
    }
}

impl World {
    /// 当前是否处于可拨动毛线球互动中。
    pub fn yarn_active(&self) -> bool {
        self.yarn.is_active() && !self.yarn_blocked()
    }

    /// 导出只读毛线球视觉与物理状态快照（未激活或命中安全门控时返回 `None`）。
    pub fn yarn_visual_state(&self) -> Option<YarnVisualState> {
        if self.yarn_blocked() {
            None
        } else {
            self.yarn.snapshot()
        }
    }

    /// 当前是否命中毛线球安全退出与互斥门控。
    pub(super) fn yarn_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.do_not_disturb
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
            || self.behavior.is_held()
    }

    /// 安全退出毛线球互动并释放注视覆写。
    pub(super) fn exit_yarn_safely(&mut self) {
        if self.yarn.owns_look {
            self.explicit_look = None;
        }
        self.yarn.reset();
    }

    /// 处理 `Event::YarnBall` 控制命令。
    pub(super) fn handle_yarn_command(&mut self, cmd: YarnCommand) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        match cmd {
            YarnCommand::Spawn => self.spawn_yarn_ball(now),
            YarnCommand::Flick { vx } => self.flick_yarn_ball(vx, now),
            YarnCommand::Stop => {
                self.exit_yarn_safely();
                vec![Effect::Present]
            }
        }
    }

    fn yarn_bounds_logical(&self) -> (f32, f32, f32) {
        let area = self.area();
        let scale = safe_scale(self.scale);
        let win_left = self.pos.x as f32 / scale;
        let win_w = (self.size.x.max(1)) as f32 / scale;
        // 严格约束在猫窗 192×288 安全可见区相对坐标 `lx ∈ [32.0, 160.0]` 内，任意位置与 DPI 均不裁切。
        let (local_min, local_max) = if win_w >= YARN_LOCAL_MAX_X + YARN_RADIUS_PX {
            (YARN_LOCAL_MIN_X, YARN_LOCAL_MAX_X)
        } else {
            let lo = (win_w * 0.2).clamp(YARN_RADIUS_PX, YARN_LOCAL_MIN_X);
            let hi = (win_w - lo).max(lo);
            (lo, hi)
        };
        let min_x = win_left + local_min;
        let max_x = (win_left + local_max).max(min_x);
        let win_bottom = (i64::from(self.pos.y) + i64::from(self.size.y)) as f32 / scale;
        let area_bottom = (i64::from(area.y) + i64::from(area.h)) as f32 / scale;
        let ground_y = win_bottom.min(area_bottom);
        (min_x, max_x, ground_y)
    }

    fn spawn_yarn_ball(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.yarn_blocked() {
            self.exit_yarn_safely();
            return Vec::new();
        }
        self.exit_env_act_safely();
        self.leave_nest_gracefully();
        self.exit_peer_skit_safely();
        self.exit_breathing_safely();
        self.exit_hand_play_safely();
        let (min_x, max_x, ground_y) = self.yarn_bounds_logical();
        let mid_x = (min_x + max_x) * 0.5;
        let dir = if self.behavior.facing_left { -1.0 } else { 1.0 };
        let start_x = (mid_x + dir * 28.0).clamp(min_x, max_x);

        self.yarn.reset();
        self.yarn.active = true;
        self.yarn.x = start_x;
        self.yarn.y = ground_y - YARN_RADIUS_PX;
        self.yarn.vx = dir * YARN_DEFAULT_SPAWN_VX;
        self.yarn.vy = 110.0;
        self.yarn.spin_rad = 0.0;
        self.yarn.bounce_height = 6.0;
        self.yarn.bounce_squash = 0.22;
        self.yarn.bat_count = 0;
        self.yarn.bounce_count = 0;
        self.yarn.bat_cooldown_ms = YARN_BAT_COOLDOWN_MS;
        self.wake_behavior(now);
        self.sync_yarn_look();

        let mut effects = Vec::new();
        if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.62, now) {
            effects.push(snd);
        }
        effects.push(Effect::Present);
        effects
    }

    fn flick_yarn_ball(&mut self, raw_vx: f32, now: MonoMs) -> Vec<Effect> {
        if self.yarn_blocked() {
            self.exit_yarn_safely();
            return Vec::new();
        }
        let mut effects = Vec::new();
        if !self.yarn.active {
            effects.extend(self.spawn_yarn_ball(now));
            if !self.yarn.active {
                return effects;
            }
        }
        let vx = if raw_vx.is_finite() && raw_vx.abs() >= YARN_STOP_EPS_PX_S {
            raw_vx.clamp(-YARN_MAX_SPEED_PX_S, YARN_MAX_SPEED_PX_S)
        } else {
            let dir = if self.behavior.facing_left { -1.0 } else { 1.0 };
            dir * YARN_DEFAULT_FLICK_VX
        };
        self.yarn.vx = vx;
        self.yarn.vy = self.yarn.vy.max(95.0);
        self.yarn.bounce_squash = self.yarn.bounce_squash.max(0.28);
        self.yarn.idle_ms = 0;
        self.sync_yarn_look();
        if let Some(snd) = self.try_emit_sound(SoundCue::Pounce, 0.55, now) {
            effects.push(snd);
        }
        if !effects.iter().any(|e| matches!(e, Effect::Present)) {
            effects.push(Effect::Present);
        }
        effects
    }

    fn sync_yarn_look(&mut self) {
        if !self.yarn.active {
            return;
        }
        let scale = safe_scale(self.scale);
        let px = (self.yarn.x * scale).round() as i32;
        let py = (self.yarn.y * scale).round() as i32;
        self.explicit_look = Some(Point::new(px, py));
        self.yarn.owns_look = true;
    }

    fn finish_yarn_session(&mut self, now: MonoMs, reward: bool) -> Vec<Effect> {
        self.exit_yarn_safely();
        let mut effects = Vec::new();
        if !reward || self.behavior.is_physical() {
            return effects;
        }
        self.stats.apply(Action::Play);
        self.affect.apply_impulse(AffectChannel::Joy, 0.26);
        self.rig_blender.apply_impulse(0.0, 85.0, 6.0);
        if let Some(snd) = self.try_emit_sound(SoundCue::Purr, 0.62, now) {
            effects.push(snd);
        }
        if !self.perception.is_quiet()
            && !self.cover.is_active()
            && !self.perception.password_focus
            && !self.pomodoro.is_quiet_focus()
            && !self.do_not_disturb
        {
            effects.push(Effect::Speak {
                text: String::new(),
                ms: 2_800,
                reason: Reason::Petted {
                    action: Action::Play,
                },
            });
        }
        effects
    }

    /// 每拍推进毛线球摩擦减速、边界反弹、鼠标靠近拨动与猫追逐拍击。
    pub(super) fn tick_yarn_ball(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if !self.yarn.active {
            return Vec::new();
        }
        if self.yarn_blocked() {
            self.exit_yarn_safely();
            return Vec::new();
        }

        let mut effects = Vec::new();
        let dt = (dt_ms as f32 / 1000.0).min(0.25);
        self.yarn.elapsed_ms = self.yarn.elapsed_ms.saturating_add(dt_ms);
        self.yarn.bat_cooldown_ms = self.yarn.bat_cooldown_ms.saturating_sub(dt_ms);
        self.yarn.cursor_flick_cooldown_ms =
            self.yarn.cursor_flick_cooldown_ms.saturating_sub(dt_ms);
        self.yarn.turn_cooldown_ms = self.yarn.turn_cooldown_ms.saturating_sub(dt_ms);

        let (min_x, max_x, ground_y) = self.yarn_bounds_logical();
        let scale = safe_scale(self.scale);

        // 1. 垂直弹跳与微压扁回弹。
        if dt > 0.0 {
            self.yarn.bounce_squash *= (-dt * 12.0).exp();
            if self.yarn.bounce_squash < 0.01 {
                self.yarn.bounce_squash = 0.0;
            }
            if self.yarn.bounce_height > 0.0 || self.yarn.vy > 0.0 {
                self.yarn.vy -= YARN_GRAVITY_PX_S2 * dt;
                self.yarn.bounce_height += self.yarn.vy * dt;
                if self.yarn.bounce_height <= 0.0 {
                    let impact = (-self.yarn.vy).max(0.0);
                    self.yarn.bounce_height = 0.0;
                    if impact > 35.0 {
                        self.yarn.vy = impact * 0.42;
                        self.yarn.bounce_squash = (impact / 280.0).clamp(0.18, 0.72);
                    } else {
                        self.yarn.vy = 0.0;
                    }
                }
            }

            // 2. 水平位移、无滑动滚转角与地面摩擦减速。
            let dx = self.yarn.vx * dt;
            self.yarn.x += dx;
            self.yarn.spin_rad += dx / YARN_RADIUS_PX;

            let decel = YARN_FRICTION_PX_S2 * dt;
            if self.yarn.vx.abs() <= decel || self.yarn.vx.abs() < YARN_STOP_EPS_PX_S {
                self.yarn.vx = 0.0;
            } else {
                self.yarn.vx -= self.yarn.vx.signum() * decel;
            }

            // 3. 左右工作区边缘轻快反弹。
            if self.yarn.x <= min_x {
                self.yarn.x = min_x;
                if self.yarn.vx < 0.0 {
                    self.yarn.vx = (self.yarn.vx.abs() * YARN_EDGE_RESTITUTION)
                        .clamp(YARN_STOP_EPS_PX_S, YARN_MAX_SPEED_PX_S);
                    self.yarn.vy = self.yarn.vy.max(85.0);
                    self.yarn.bounce_squash = self.yarn.bounce_squash.max(0.45);
                    self.yarn.bounce_count = self.yarn.bounce_count.saturating_add(1);
                    if let Some(snd) = self.try_emit_sound(SoundCue::Land, 0.45, now) {
                        effects.push(snd);
                    }
                }
            } else if self.yarn.x >= max_x {
                self.yarn.x = max_x;
                if self.yarn.vx > 0.0 {
                    self.yarn.vx = -(self.yarn.vx.abs() * YARN_EDGE_RESTITUTION)
                        .clamp(YARN_STOP_EPS_PX_S, YARN_MAX_SPEED_PX_S);
                    self.yarn.vy = self.yarn.vy.max(85.0);
                    self.yarn.bounce_squash = self.yarn.bounce_squash.max(0.45);
                    self.yarn.bounce_count = self.yarn.bounce_count.saturating_add(1);
                    if let Some(snd) = self.try_emit_sound(SoundCue::Land, 0.45, now) {
                        effects.push(snd);
                    }
                }
            }
        }
        self.yarn.y = ground_y - YARN_RADIUS_PX - self.yarn.bounce_height;

        // 4. 鼠标靠近拨动：光标掠过毛线球时赋予方向推力。
        if let Some(cursor) = self.cursor.or(self.perception.cursor) {
            let cx = cursor.x as f32 / scale;
            let cy = cursor.y as f32 / scale;
            let prev_cx = self.yarn.last_cursor_x.replace(cx);
            let dist = (cx - self.yarn.x).hypot(cy - self.yarn.y);
            if dist <= YARN_CURSOR_FLICK_RANGE_PX && self.yarn.cursor_flick_cooldown_ms == 0 {
                let delta = prev_cx.map_or(0.0, |px| cx - px);
                let push_dir = if delta.abs() >= 2.0 {
                    delta.signum()
                } else if (self.yarn.x - cx).abs() >= 1.0 {
                    (self.yarn.x - cx).signum()
                } else {
                    1.0
                };
                let boost = (240.0 + delta.abs() * 14.0).clamp(240.0, YARN_MAX_SPEED_PX_S);
                self.yarn.vx = push_dir * boost;
                self.yarn.vy = self.yarn.vy.max(110.0);
                self.yarn.bounce_squash = self.yarn.bounce_squash.max(0.32);
                self.yarn.idle_ms = 0;
                self.yarn.cursor_flick_cooldown_ms = YARN_CURSOR_FLICK_COOLDOWN_MS;
                effects.extend(self.record_play_trust_and_habit(
                    Some(crate::stats::bonding::PlayTrustKind::YarnBall),
                    Some(crate::stats::habits::PlayHabitKind::YarnBall),
                    now,
                ));
            }
        }

        // 5. 猫锁定眼神、慢跑追逐与近距伸爪拍击再加速。
        self.sync_yarn_look();
        let cat_cx = (self.pos.x.saturating_add(self.size.x / 2)) as f32 / scale;
        let dx_to_ball = self.yarn.x - cat_cx;
        if !self.behavior.is_physical()
            && self.yarn.turn_cooldown_ms == 0
            && dx_to_ball.abs() > YARN_TURN_DEADZONE_PX
        {
            let want_left = dx_to_ball < 0.0;
            if want_left != self.behavior.facing_left {
                self.behavior.facing_left = want_left;
                self.yarn.turn_cooldown_ms = YARN_TURN_COOLDOWN_MS;
            }
        }

        if dx_to_ball.abs() <= YARN_BAT_RANGE_PX
            && self.yarn.bat_cooldown_ms == 0
            && !self.behavior.is_physical()
        {
            // 窗口安全区内近距伸爪拍击：尽量往宽阔一侧柔和拨出，触边弹性反弹减速。
            let room_right = max_x - self.yarn.x;
            let room_left = self.yarn.x - min_x;
            let bat_dir = if room_right < 42.0 {
                -1.0
            } else if room_left < 42.0 || dx_to_ball >= 0.0 {
                1.0
            } else {
                -1.0
            };
            self.yarn.vx = bat_dir * 220.0;
            self.yarn.vy = 135.0;
            self.yarn.bounce_squash = 0.36;
            self.yarn.idle_ms = 0;
            self.yarn.bat_count = self.yarn.bat_count.saturating_add(1);
            self.milestones.note_yarn_bat();
            self.yarn.bat_cooldown_ms = YARN_BAT_COOLDOWN_MS;
            self.rig_blender.apply_impulse(bat_dir * 55.0, -45.0, 7.0);
            if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.62, now) {
                effects.push(snd);
            }
            if self.yarn.bat_count >= YARN_MAX_BATS {
                effects.extend(self.finish_yarn_session(now, true));
                return effects;
            }
        } else if dx_to_ball.abs() > YARN_BAT_RANGE_PX
            && self.behavior.current == Behavior::Idle
            && self.support.is_none_or(|s| s.is_work_floor())
        {
            let dir = if dx_to_ball < 0.0 { -1 } else { 1 };
            let _ = self.request_walk(dir, now);
        }

        // 6. 静止超时或总时长到点自然收起。
        if self.yarn.vx.abs() < YARN_STOP_EPS_PX_S && self.yarn.bounce_height <= 0.5 {
            self.yarn.idle_ms = self.yarn.idle_ms.saturating_add(dt_ms);
        } else {
            self.yarn.idle_ms = 0;
        }
        if self.yarn.idle_ms >= YARN_IDLE_TIMEOUT_MS || self.yarn.elapsed_ms >= YARN_MAX_DURATION_MS
        {
            let played = self.yarn.bat_count > 0;
            effects.extend(self.finish_yarn_session(now, played));
        }

        effects
    }
}
