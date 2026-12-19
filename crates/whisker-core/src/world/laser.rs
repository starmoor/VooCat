//! 激光红点逗猫状态机、体力收尾、安全退出门控与只读视觉快照。

use super::*;

/// 单次逗猫会话累计扑击次数上限，达到后优雅退出并休息或满足踩奶。
pub const LASER_MAX_POUNCES: u8 = 5;
/// 单次逗猫会话最大持续时长（毫秒）。
pub const LASER_MAX_DURATION_MS: u64 = 45_000;
/// 伏低潜行进入蓄力扭屁股的最短铺垫时长（毫秒）。
pub const LASER_STALK_MIN_MS: u64 = 240;
/// 光标停稳后触发蓄力扑击的静止时长（毫秒）。
pub const LASER_STALK_STILL_TRIGGER_MS: u64 = 220;
/// 视作近距可直接进入蓄力扑击的逻辑像素距离。
pub const LASER_STALK_NEAR_PX: f32 = 170.0;
/// 蓄力扭屁股持续时长（毫秒）。
pub const LASER_WIGGLE_MS: u64 = 320;
/// 扑击落地后的喘息冷却时长（毫秒）。
pub const LASER_COOLDOWN_MS: u64 = 650;
/// 扑击落地尘土特效衰减总时长（毫秒）。
pub const LASER_DUST_MS: u64 = 450;
/// 红点短拖尾保留的最大点数。
pub const LASER_TRAIL_MAX: usize = 8;
/// 视作红点静止的移动容差（逻辑像素）。
const LASER_DOT_STILL_EPS_PX: f32 = 8.0;
/// 记录新拖尾采样点的最小位移（逻辑像素）。
const LASER_TRAIL_MIN_STEP_PX: f32 = 2.0;
/// 触发疲劳收尾的疲劳值阈值。
const LASER_FATIGUE_STOP: f32 = 78.0;
/// 收尾时偏好踩奶而非打哈欠休息的疲劳上限。
const LASER_KNEAD_MAX_FATIGUE: f32 = 72.0;

/// 激光红点逗猫状态机阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaserPhase {
    Inactive,
    /// 伏低潜行：锁定红点方向、瞳孔放大，远距时缓慢靠近。
    Stalk,
    /// 蓄力扭屁股：压低身姿高频摆动准备扑击。
    Wiggle,
    /// 扑击追踪：执行真实水平位移扑击。
    Pounce,
    /// 扑后喘息冷却：短暂停顿后再进入下一轮潜行或收尾。
    Cooldown,
}

impl LaserPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Stalk => "stalk",
            Self::Wiggle => "wiggle",
            Self::Pounce => "pounce",
            Self::Cooldown => "cooldown",
        }
    }
}

/// 红点短拖尾的单个逻辑坐标采样点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaserTrailPoint {
    pub x: f32,
    pub y: f32,
    /// 归一化残影强度（`0.0..=1.0`）。
    pub alpha: f32,
}

/// 最近一次扑击落地的尘土特效参数（供渲染层绘制）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaserDustFx {
    /// 落点逻辑 X 坐标。
    pub x: f32,
    /// 落点逻辑 Y 坐标。
    pub y: f32,
    /// 归一化衰减进度（`0.0` 刚落地 → `1.0` 消散完毕）。
    pub decay: f32,
    /// 落地冲击强度（`0.0..=1.0`）。
    pub impact: f32,
    /// 本次扑击是否命中红点。
    pub hit: bool,
}

/// 供渲染层与控制面直连的只读激光逗猫视觉状态快照。
#[derive(Debug, Clone, PartialEq)]
pub struct LaserVisualState {
    pub active: bool,
    pub phase: LaserPhase,
    /// 红点当前逻辑坐标（未激活或光标不在工作区内时为 `None`）。
    pub dot: Option<(f32, f32)>,
    /// 红点短拖尾点列（从旧到新，最多 `LASER_TRAIL_MAX` 个点）。
    pub trail: Vec<LaserTrailPoint>,
    /// 最近扑击落地尘土位置与衰减进度。
    pub landing_dust: Option<LaserDustFx>,
    /// 本次会话累计扑击次数。
    pub pounce_count: u8,
    /// 本次会话累计命中次数。
    pub hit_count: u8,
    /// 本次会话累计扑空次数。
    pub miss_count: u8,
    /// 剩余体力比例（`0.0..=1.0`）。
    pub stamina: f32,
    /// 最近一次扑击命中结果（`Some(true)` 命中，`Some(false)` 扑空）。
    pub last_pounce_hit: Option<bool>,
}

/// `World` 内部持有的激光逗猫状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct LaserState {
    active: bool,
    phase: LaserPhase,
    phase_ms: u64,
    elapsed_ms: u64,
    dot_phys: Option<Point>,
    dot_logical: Option<(f32, f32)>,
    last_dot_phys: Option<Point>,
    dot_still_ms: u64,
    trail: Vec<LaserTrailPoint>,
    landing_dust: Option<LaserDustFx>,
    dust_ms: u64,
    pounce_count: u8,
    hit_count: u8,
    miss_count: u8,
    last_pounce_hit: Option<bool>,
    outcome_recorded: bool,
    owns_look: bool,
}

impl LaserState {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            phase: LaserPhase::Inactive,
            phase_ms: 0,
            elapsed_ms: 0,
            dot_phys: None,
            dot_logical: None,
            last_dot_phys: None,
            dot_still_ms: 0,
            trail: Vec::with_capacity(LASER_TRAIL_MAX),
            landing_dust: None,
            dust_ms: 0,
            pounce_count: 0,
            hit_count: 0,
            miss_count: 0,
            last_pounce_hit: None,
            outcome_recorded: false,
            owns_look: false,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn is_animating(&self) -> bool {
        self.active || self.landing_dust.is_some()
    }

    fn stamina_ratio(&self, fatigue: f32) -> f32 {
        let count_rem = 1.0 - (f32::from(self.pounce_count) / f32::from(LASER_MAX_POUNCES));
        let time_rem = 1.0 - (self.elapsed_ms as f32 / LASER_MAX_DURATION_MS as f32);
        let fatigue_rem = 1.0 - (fatigue / LASER_FATIGUE_STOP);
        count_rem.min(time_rem).min(fatigue_rem).clamp(0.0, 1.0)
    }

    fn reset_session(&mut self, clear_dust: bool) {
        self.active = false;
        self.phase = LaserPhase::Inactive;
        self.phase_ms = 0;
        self.elapsed_ms = 0;
        self.dot_phys = None;
        self.dot_logical = None;
        self.last_dot_phys = None;
        self.dot_still_ms = 0;
        self.trail.clear();
        self.outcome_recorded = false;
        self.owns_look = false;
        if clear_dust {
            self.landing_dust = None;
            self.dust_ms = 0;
        }
    }
}

impl World {
    /// 当前是否处于激光红点逗猫模式。
    pub fn laser_active(&self) -> bool {
        self.laser.is_active()
    }

    /// 导出供渲染层与控制面直连的只读激光逗猫视觉状态；命中隐私或安全门控时立即隐藏红点与拖尾。
    pub fn laser_visual_state(&self) -> LaserVisualState {
        if self.laser_blocked() {
            return LaserVisualState {
                active: false,
                phase: LaserPhase::Inactive,
                dot: None,
                trail: Vec::new(),
                landing_dust: None,
                pounce_count: self.laser.pounce_count,
                hit_count: self.laser.hit_count,
                miss_count: self.laser.miss_count,
                stamina: 0.0,
                last_pounce_hit: self.laser.last_pounce_hit,
            };
        }
        let stamina = if self.laser.active {
            self.laser.stamina_ratio(self.stats.needs().fatigue)
        } else {
            0.0
        };
        LaserVisualState {
            active: self.laser.active,
            phase: self.laser.phase,
            dot: self.laser.dot_logical,
            trail: self.laser.trail.clone(),
            landing_dust: self.laser.landing_dust,
            pounce_count: self.laser.pounce_count,
            hit_count: self.laser.hit_count,
            miss_count: self.laser.miss_count,
            stamina,
            last_pounce_hit: self.laser.last_pounce_hit,
        }
    }

    /// 当前环境是否命中激光逗猫安全退出门控。
    pub(super) fn laser_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.do_not_disturb
    }

    /// 开启或关闭激光红点逗猫模式；若触发安全门控则拒绝开启并安全保持关闭。
    pub fn set_laser_mode(&mut self, enabled: bool) -> Vec<Effect> {
        if !enabled {
            self.exit_laser_safely(false);
            return vec![Effect::Present];
        }
        if self.laser_blocked() {
            self.exit_laser_safely(true);
            return Vec::new();
        }
        self.exit_peek_box_safely();
        self.exit_treat_safely();
        self.exit_yarn_safely();
        self.exit_env_act_safely();
        self.leave_nest_gracefully();
        self.exit_peer_skit_safely();
        if !self.laser.active {
            self.laser.reset_session(false);
            self.laser.active = true;
            self.laser.phase = LaserPhase::Stalk;
            self.laser.pounce_count = 0;
            self.laser.hit_count = 0;
            self.laser.miss_count = 0;
            self.laser.last_pounce_hit = None;
            if let Some(now) = self.last_mono {
                self.wake_behavior(now);
            }
            self.update_laser_dot(0);
        }
        vec![Effect::Present]
    }

    /// 触发安全退出门控或外部关闭时立刻清理红点状态与注视覆写。
    pub(super) fn exit_laser_safely(&mut self, clear_dust: bool) {
        if self.laser.owns_look {
            self.explicit_look = None;
        }
        self.laser.reset_session(clear_dust);
    }

    fn stamina_exhausted(&self) -> bool {
        self.laser.pounce_count >= LASER_MAX_POUNCES
            || self.laser.elapsed_ms >= LASER_MAX_DURATION_MS
            || self.stats.needs().fatigue >= LASER_FATIGUE_STOP
    }

    /// 体力或时长达到阈值时优雅收尾：命中且体力尚可则满足踩奶，否则打哈欠喘气休息。
    fn finish_laser_session(&mut self, now: MonoMs) -> Vec<Effect> {
        let hit_any = self.laser.hit_count > 0;
        let fatigue = self.stats.needs().fatigue;
        self.exit_laser_safely(false);
        let mut effects = Vec::new();
        if self.laser_blocked() || self.behavior.is_physical() {
            return effects;
        }
        let target = if hit_any && fatigue < LASER_KNEAD_MAX_FATIGUE {
            Behavior::Knead
        } else {
            Behavior::Yawn
        };
        self.perform_behavior(target, now);
        self.current_rig = None;
        let cue = if target == Behavior::Knead {
            (SoundCue::Purr, 0.55)
        } else {
            (SoundCue::Yawn, 0.60)
        };
        if let Some(snd) = self.try_emit_sound(cue.0, cue.1, now) {
            effects.push(snd);
        }
        effects
    }

    /// 根据当前光标更新红点坐标、短拖尾与静止计时（仅限当前工作区内）。
    fn update_laser_dot(&mut self, dt_ms: u64) {
        let dt_s = dt_ms as f32 / 1000.0;
        if dt_s > 0.0 {
            for pt in &mut self.laser.trail {
                pt.alpha = (pt.alpha - dt_s * 3.2).max(0.0);
            }
            self.laser.trail.retain(|pt| pt.alpha > 0.02);
        }

        let area = self.area();
        let scale = safe_scale(self.scale);
        let cursor_in_area = self
            .cursor
            .or(self.perception.cursor)
            .filter(|c| area.contains(*c));

        let Some(pos) = cursor_in_area else {
            self.laser.dot_phys = None;
            self.laser.dot_logical = None;
            self.laser.last_dot_phys = None;
            self.laser.dot_still_ms = 0;
            if self.laser.owns_look {
                self.explicit_look = None;
                self.laser.owns_look = false;
            }
            return;
        };

        let lx = pos.x as f32 / scale;
        let ly = pos.y as f32 / scale;
        if let Some(prev) = self.laser.last_dot_phys {
            let dx = (i64::from(pos.x) - i64::from(prev.x)) as f32;
            let dy = (i64::from(pos.y) - i64::from(prev.y)) as f32;
            let moved_logical = dx.hypot(dy) / scale;
            if moved_logical <= LASER_DOT_STILL_EPS_PX {
                self.laser.dot_still_ms = self.laser.dot_still_ms.saturating_add(dt_ms);
            } else {
                self.laser.dot_still_ms = 0;
            }
        } else {
            self.laser.dot_still_ms = 0;
        }

        let push_trail = self
            .laser
            .trail
            .last()
            .is_none_or(|last| (lx - last.x).hypot(ly - last.y) >= LASER_TRAIL_MIN_STEP_PX);
        if push_trail {
            if self.laser.trail.len() >= LASER_TRAIL_MAX {
                self.laser.trail.remove(0);
            }
            self.laser.trail.push(LaserTrailPoint {
                x: lx,
                y: ly,
                alpha: 1.0,
            });
        } else if let Some(last) = self.laser.trail.last_mut() {
            last.x = lx;
            last.y = ly;
            last.alpha = 1.0;
        }

        self.laser.dot_phys = Some(pos);
        self.laser.dot_logical = Some((lx, ly));
        self.laser.last_dot_phys = Some(pos);
        self.explicit_look = Some(pos);
        self.laser.owns_look = true;
    }

    /// 单拍行为步进前：推进尘土衰减、安全门控检查与「潜行 → 蓄力 → 扑击」节奏调度。
    pub(super) fn tick_laser_pre_step(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if let Some(dust) = self.laser.landing_dust.as_mut()
            && dt_ms > 0
        {
            self.laser.dust_ms = self.laser.dust_ms.saturating_add(dt_ms);
            if self.laser.dust_ms >= LASER_DUST_MS {
                self.laser.landing_dust = None;
                self.laser.dust_ms = 0;
            } else {
                dust.decay = (self.laser.dust_ms as f32 / LASER_DUST_MS as f32).clamp(0.0, 1.0);
            }
        }

        if !self.laser.active {
            return Vec::new();
        }
        if self.laser_blocked() {
            self.exit_laser_safely(true);
            return Vec::new();
        }

        self.laser.elapsed_ms = self.laser.elapsed_ms.saturating_add(dt_ms);
        self.laser.phase_ms = self.laser.phase_ms.saturating_add(dt_ms);
        self.update_laser_dot(dt_ms);

        if self.laser.phase != LaserPhase::Pounce && self.stamina_exhausted() {
            return self.finish_laser_session(now);
        }

        let center_x = self.pos.x.saturating_add(self.size.x / 2);
        let center_y = self.pos.y.saturating_add(self.size.y / 2);
        let scale = safe_scale(self.scale);

        if let Some(dot) = self.laser.dot_phys
            && matches!(self.laser.phase, LaserPhase::Stalk | LaserPhase::Wiggle)
            && !self.behavior.is_physical()
            && dot.x != center_x
        {
            self.behavior.facing_left = dot.x < center_x;
        }

        match self.laser.phase {
            LaserPhase::Inactive => {}
            LaserPhase::Stalk => {
                if let Some(dot) = self.laser.dot_phys {
                    let dx = (i64::from(dot.x) - i64::from(center_x)) as f32;
                    let dy = (i64::from(dot.y) - i64::from(center_y)) as f32;
                    let dist_logical = dx.hypot(dy) / scale;
                    let ready_to_wiggle = self.laser.phase_ms >= LASER_STALK_MIN_MS
                        && (dist_logical <= LASER_STALK_NEAR_PX
                            || self.laser.dot_still_ms >= LASER_STALK_STILL_TRIGGER_MS);
                    if ready_to_wiggle {
                        self.laser.phase = LaserPhase::Wiggle;
                        self.laser.phase_ms = 0;
                    } else if dist_logical > LASER_STALK_NEAR_PX
                        && self.behavior.current == Behavior::Idle
                        && dot.x != center_x
                        && self.support.is_none_or(|s| s.is_work_floor())
                    {
                        let dir = if dot.x < center_x { -1 } else { 1 };
                        let _ = self.request_walk(dir, now);
                    }
                }
            }
            LaserPhase::Wiggle => {
                if self.laser.phase_ms >= LASER_WIGGLE_MS {
                    if let Some(dot) = self.laser.dot_phys {
                        let launched =
                            self.with_behavior(|b, ctx| b.request_laser_pounce(dot, now, ctx));
                        if launched {
                            self.laser.pounce_count = self.laser.pounce_count.saturating_add(1);
                            self.laser.phase = LaserPhase::Pounce;
                            self.laser.phase_ms = 0;
                            self.laser.outcome_recorded = false;
                            self.current_rig = None;
                        } else {
                            self.laser.phase = LaserPhase::Stalk;
                            self.laser.phase_ms = 0;
                        }
                    } else {
                        self.laser.phase = LaserPhase::Stalk;
                        self.laser.phase_ms = 0;
                    }
                }
            }
            LaserPhase::Pounce => {}
            LaserPhase::Cooldown => {
                if self.laser.phase_ms >= LASER_COOLDOWN_MS {
                    if self.stamina_exhausted() {
                        return self.finish_laser_session(now);
                    }
                    self.laser.phase = LaserPhase::Stalk;
                    self.laser.phase_ms = 0;
                }
            }
        }
        Vec::new()
    }

    /// 单拍行为步进后：消费扑击触地结果、写入尘土特效与按爪满足反馈，并推进扑后冷却或体力收尾。
    pub(super) fn tick_laser_post_step(&mut self, now: MonoMs) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(outcome) = self.behavior.take_pounce_outcome() {
            let scale = safe_scale(self.scale);
            self.laser.landing_dust = Some(LaserDustFx {
                x: outcome.paw.x as f32 / scale,
                y: outcome.paw.y as f32 / scale,
                decay: 0.0,
                impact: outcome.impact,
                hit: outcome.hit,
            });
            self.laser.dust_ms = 0;

            if self.laser.active
                && self.laser.phase == LaserPhase::Pounce
                && !self.laser.outcome_recorded
            {
                self.laser.outcome_recorded = true;
                self.laser.last_pounce_hit = Some(outcome.hit);
                if outcome.hit {
                    self.laser.hit_count = self.laser.hit_count.saturating_add(1);
                    self.milestones.note_laser_catch();
                    self.stats.apply(Action::Play);
                    self.affect
                        .apply_impulse(crate::affect::AffectChannel::Joy, 0.28);
                    self.rig_blender.apply_impulse(0.0, 95.0, 6.0);
                    if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.75, now) {
                        effects.push(snd);
                    }
                    if !self.perception.is_quiet()
                        && !self.cover.is_active()
                        && !self.perception.password_focus
                        && !self.pomodoro.is_quiet_focus()
                    {
                        effects.push(Effect::Speak {
                            text: String::new(),
                            ms: 2800,
                            reason: Reason::Petted {
                                action: Action::Play,
                            },
                        });
                    }
                } else {
                    self.laser.miss_count = self.laser.miss_count.saturating_add(1);
                }
            }
        }

        if self.laser.active
            && self.laser.phase == LaserPhase::Pounce
            && self.behavior.current != Behavior::Pounce
        {
            if self.stamina_exhausted() {
                effects.extend(self.finish_laser_session(now));
            } else {
                self.laser.phase = LaserPhase::Cooldown;
                self.laser.phase_ms = 0;
            }
        }
        effects
    }

    /// 伏低潜行与蓄力扭屁股阶段的姿态叠加（仅在非物理态下叠加）。
    pub(super) fn apply_laser_pose(&self, pose: &mut crate::pose::Pose) {
        if !self.laser.active || self.behavior.is_physical() {
            return;
        }
        match self.laser.phase {
            LaserPhase::Stalk => {
                pose.mode = crate::pose::BodyMode::Stand;
                pose.body_dy += 5.0;
                pose.spine_arch = -0.10;
                pose.tail_lift = -6.0;
                pose.pupil_scale = pose.pupil_scale.max(1.32);
            }
            LaserPhase::Wiggle => {
                let t = self.laser.phase_ms as f32 / 1000.0;
                let wiggle = (t * 24.0).sin();
                pose.mode = crate::pose::BodyMode::Stand;
                pose.body_dy += 7.0;
                pose.body_dx += wiggle * 4.5;
                pose.body_tilt += wiggle * 3.5;
                pose.spine_arch = -0.14;
                pose.tail_wag += wiggle * 18.0;
                pose.pupil_scale = pose.pupil_scale.max(1.38);
            }
            LaserPhase::Inactive | LaserPhase::Pounce | LaserPhase::Cooldown => {}
        }
    }
}
