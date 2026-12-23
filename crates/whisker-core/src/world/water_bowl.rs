//! 「桌面小水碗 / 一起喝水打卡」纯内核状态机（ID-68）：走到碗边轻舔补水、抬头夸赞主人补水、6 类静默门控与互斥保护、跨日归零及只读快照导出。

use crate::{affect::AffectChannel, behavior::DayPhase, time::LocalDay};

use super::*;

/// 走近小水碗阶段时长（毫秒）。
pub const WATER_BOWL_APPROACH_MS: u64 = 650;
/// 低头轻舔喝水阶段时长（毫秒）。
pub const WATER_BOWL_LAP_MS: u64 = 2_200;
/// 抬头夸赞主人补水阶段时长（毫秒）。
pub const WATER_BOWL_PRAISE_MS: u64 = 2_400;
/// 连续喝水打卡状态保持窗口（毫秒，4 小时）。
pub const WATER_BOWL_STREAK_WINDOW_MS: u64 = 4 * 3_600_000;
/// 喝水打卡完成时的规则夸赞文案（轮换，温暖不腻）。
const WATER_BOWL_PRAISE_LINES: &[&str] = &[
    "吨吨吨，主人也快喝一口水呀~",
    "补水打卡成功！今天一起多喝水~",
    "咕嘟咕嘟，润润嗓子继续加油~",
];
/// 喝水夸赞气泡展示时长（毫秒）。
const WATER_BOWL_SPEAK_MS: u64 = 4_500;

/// 桌面小水碗互动阶段。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WaterBowlPhase {
    #[default]
    Hidden,
    Approaching,
    Lapping,
    Praising,
}

impl WaterBowlPhase {
    /// 稳定协议字符串标签（`hidden|approaching|lapping|praising`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Approaching => "approaching",
            Self::Lapping => "lapping",
            Self::Praising => "praising",
        }
    }
}

/// 供 `pet-art`、`win-ui` 与控制面直连的只读小水碗状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterBowlSnapshot {
    pub phase: WaterBowlPhase,
    pub active: bool,
    pub elapsed_ms: u64,
    /// 小水碗相对猫咪窗口中心底部的逻辑像素偏移 `(dx, dy)`。
    pub bowl_offset_px: (f32, f32),
    /// 水波纹归一化相位（`0.0..=1.0`）。
    pub ripple_phase: f32,
    /// 今日喝水打卡次数。
    pub drinks_today: u32,
    /// 是否处于连续喝水打卡窗口内。
    pub streak_active: bool,
}

/// 桌面道具（猫窝、小水碗与小花盆）一键复位后的锚点快照（ID-73 / ID-79）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropAnchorsSnapshot {
    pub nest_anchor_x: i32,
    pub nest_placed: bool,
    pub water_bowl_anchor: Point,
    pub plant_anchor: Point,
    pub work_area: Rect,
}

/// `World` 内部持有的小水碗状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct WaterBowlState {
    phase: WaterBowlPhase,
    elapsed_ms: u64,
    ripple_phase: f32,
    day: Option<LocalDay>,
    drinks_today: u32,
    last_drink_at: Option<MonoMs>,
    facing_left: bool,
    anchor: Option<Point>,
}

impl WaterBowlState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn is_active(&self) -> bool {
        self.phase != WaterBowlPhase::Hidden
    }

    pub(super) fn sync_day(&mut self, day: LocalDay) {
        match self.day {
            None => self.day = Some(day),
            Some(prev) if day.0 > prev.0 => {
                self.drinks_today = 0;
                self.day = Some(day);
            }
            Some(_) => {}
        }
    }

    fn reset_active(&mut self) {
        self.phase = WaterBowlPhase::Hidden;
        self.elapsed_ms = 0;
        self.ripple_phase = 0.0;
    }

    fn snapshot(&self, now: MonoMs) -> WaterBowlSnapshot {
        let dir = if self.facing_left { -1.0 } else { 1.0 };
        let streak_active = self
            .last_drink_at
            .is_some_and(|t| now.0.saturating_sub(t.0) <= WATER_BOWL_STREAK_WINDOW_MS);
        let ripple_phase = if self.ripple_phase.is_finite() {
            self.ripple_phase.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let raw_dx: f32 = dir * 38.0;
        let dx = if raw_dx.is_finite() {
            raw_dx.clamp(-240.0, 240.0)
        } else {
            0.0
        };
        WaterBowlSnapshot {
            phase: self.phase,
            active: self.is_active(),
            elapsed_ms: self.elapsed_ms,
            bowl_offset_px: (dx, 0.0),
            ripple_phase,
            drinks_today: self.drinks_today,
            streak_active,
        }
    }
}

impl World {
    /// 导出只读桌面小水碗状态快照（命中静默门控时 `active` 立即返回 `false`）。
    pub fn water_bowl_snapshot(&self) -> WaterBowlSnapshot {
        let now = self.last_mono.unwrap_or(self.last_tick);
        let mut snap = self.water_bowl.snapshot(now);
        if self.water_bowl_blocked() {
            snap.active = false;
            snap.phase = WaterBowlPhase::Hidden;
            snap.ripple_phase = 0.0;
        }
        snap
    }

    /// 供 `quick_timer` 等喝水提醒联动的只读判断：当前是否允许安全发起一起喝水打卡。
    pub fn can_drink_together(&self) -> bool {
        !self.water_bowl_blocked() && !self.water_bowl_excluded()
    }

    /// 6 类静默门控：全屏免打扰、密码框/捂眼、专注期、夜间深度睡眠、引导/退场及拎起态。
    pub(super) fn water_bowl_blocked(&self) -> bool {
        let night_deep_sleep =
            self.behavior.current == Behavior::Sleep && self.day_phase() == DayPhase::LateNight;
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.do_not_disturb
            || self.pomodoro.is_quiet_focus()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || night_deep_sleep
    }

    /// 其他独占演出活跃时主动让位，不强行抢占。
    fn water_bowl_excluded(&self) -> bool {
        self.yarn_active()
            || self.sunbath_active()
            || self.scratch_break_active()
            || self.nest_occupied()
            || self.peer_skit_active()
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
    }

    /// 同步本地自然日以跨日清零 `drinks_today`。
    pub(super) fn sync_water_bowl_day(&mut self, day: LocalDay) {
        self.water_bowl.sync_day(day);
    }

    /// 查询最近一次复位写入的小水碗物理锚点。
    pub fn water_bowl_anchor(&self) -> Option<Point> {
        self.water_bowl.anchor
    }

    /// 一键将猫窝与小水碗锚点安全归位到当前主工作区右下安全区（互不重叠，零 panic / 零 NaN，ID-73）。
    pub fn reset_prop_anchors(&mut self) -> PropAnchorsSnapshot {
        let area = self.area();
        let safe_w = area.w.max(0);
        let safe_h = area.h.max(0);
        let min_x = area.x;
        let max_nest_x = area
            .x
            .saturating_add(safe_w.saturating_sub(self.size.x.max(0)))
            .max(min_x);
        let nest_target_x = max_nest_x.saturating_sub(48).clamp(min_x, max_nest_x);
        let nest_anchor_x = self.reset_nest_anchor_to(nest_target_x);

        let max_point_x = area.x.saturating_add(safe_w.saturating_sub(1)).max(min_x);
        let gap = (self.size.x.max(0) / 2).max(64);
        let bowl_x = nest_anchor_x.saturating_sub(gap).clamp(min_x, max_point_x);
        let bowl_y = area.y.saturating_add(safe_h.saturating_sub(1)).max(area.y);
        let bowl_anchor = Point::new(bowl_x, bowl_y);
        self.water_bowl.anchor = Some(bowl_anchor);
        self.water_bowl.ripple_phase = 0.0;
        if self.water_bowl_blocked() {
            self.exit_water_bowl_safely();
        }
        let mut plant_x = bowl_x.saturating_sub(gap).clamp(min_x, max_point_x);
        if safe_w >= 3 && (plant_x == bowl_x || plant_x == nest_anchor_x) {
            plant_x = min_x.saturating_add(24).clamp(min_x, max_point_x);
        }
        let plant_anchor = Point::new(plant_x, bowl_y);
        self.reset_plant_anchor_to(plant_anchor);
        PropAnchorsSnapshot {
            nest_anchor_x,
            nest_placed: self.nest_status().placed,
            water_bowl_anchor: bowl_anchor,
            plant_anchor,
            work_area: Rect::new(area.x, area.y, safe_w, safe_h),
        }
    }

    /// 安全收起桌面小水碗状态。
    pub(super) fn exit_water_bowl_safely(&mut self) {
        self.water_bowl.reset_active();
    }

    /// 处理 `Event::DrinkTogether`：启动一次小水碗喝水打卡并递增今日与累计里程碑计数。
    pub(super) fn handle_drink_together(&mut self) -> Vec<Effect> {
        if self.water_bowl_blocked() || self.water_bowl_excluded() {
            return Vec::new();
        }
        let now = self.last_mono.unwrap_or(self.last_tick);
        self.exit_breathing_safely();
        self.wake_behavior(now);
        self.water_bowl.phase = WaterBowlPhase::Approaching;
        self.water_bowl.elapsed_ms = 0;
        self.water_bowl.ripple_phase = 0.0;
        self.water_bowl.facing_left = self.behavior.facing_left;
        self.water_bowl.drinks_today = self.water_bowl.drinks_today.saturating_add(1);
        self.water_bowl.last_drink_at = Some(now);
        self.milestones.note_drink_checkin();
        self.stats.apply(Action::Drink);
        self.affect.apply_impulse(AffectChannel::Joy, 0.14);
        let mut effects =
            self.apply_trust_event(crate::stats::bonding::TrustEvent::DrinkTogether, now);
        effects.extend(self.sample_circadian_on_interaction());
        effects.push(Effect::Present);
        effects
    }

    /// 每拍推进小水碗状态机与水波纹相位，在舔水转夸赞时输出轻快补水鼓励。
    pub(super) fn tick_water_bowl(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if !self.water_bowl.is_active() {
            return Vec::new();
        }
        if self.water_bowl_blocked() {
            self.exit_water_bowl_safely();
            return Vec::new();
        }
        self.water_bowl.elapsed_ms = self.water_bowl.elapsed_ms.saturating_add(dt_ms);
        match self.water_bowl.phase {
            WaterBowlPhase::Hidden => Vec::new(),
            WaterBowlPhase::Approaching => {
                if self.water_bowl.elapsed_ms >= WATER_BOWL_APPROACH_MS {
                    self.water_bowl.phase = WaterBowlPhase::Lapping;
                    self.water_bowl.elapsed_ms = 0;
                    self.water_bowl.ripple_phase = 0.0;
                }
                Vec::new()
            }
            WaterBowlPhase::Lapping => {
                let speed = 1.0 / 900.0;
                self.water_bowl.ripple_phase =
                    (self.water_bowl.ripple_phase + dt_ms as f32 * speed).fract();
                if self.water_bowl.elapsed_ms >= WATER_BOWL_LAP_MS {
                    self.water_bowl.phase = WaterBowlPhase::Praising;
                    self.water_bowl.elapsed_ms = 0;
                    self.water_bowl.ripple_phase = 0.0;
                    let idx = (self.water_bowl.drinks_today as usize).saturating_sub(1)
                        % WATER_BOWL_PRAISE_LINES.len();
                    let text = WATER_BOWL_PRAISE_LINES[idx].to_string();
                    self.say_with_kind(
                        text.clone(),
                        crate::behavior::SpeechKind::Passive,
                        now,
                        WATER_BOWL_SPEAK_MS,
                    );
                    self.affect.apply_impulse(AffectChannel::Joy, 0.12);
                    let mut effects = Vec::with_capacity(3);
                    if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.72, now) {
                        effects.push(snd);
                    }
                    effects.push(Effect::Speak {
                        text,
                        ms: WATER_BOWL_SPEAK_MS,
                        reason: Reason::Water,
                    });
                    effects.push(Effect::Present);
                    return effects;
                }
                Vec::new()
            }
            WaterBowlPhase::Praising => {
                if self.water_bowl.elapsed_ms >= WATER_BOWL_PRAISE_MS {
                    self.exit_water_bowl_safely();
                    return vec![Effect::Present];
                }
                Vec::new()
            }
        }
    }

    /// 供 `World::raw_pose` 采样当前一起喝水三段动作姿态（走近低头、伏碗吐舌轻舔、抬头开心夸赞）。
    /// 水碗视觉已由 `scene::water_bowl` 叠加层绘制，故此处保持 `pose.prop = Prop::None` 避免重复绘制碗。
    pub(super) fn sample_active_water_bowl_pose(&self) -> Option<crate::pose::Pose> {
        if !self.water_bowl.is_active() || self.water_bowl_blocked() || self.behavior.is_physical()
        {
            return None;
        }
        use crate::pose::{BodyMode, Emotion, Pose, Prop};
        use crate::stage_prop::{PropKind, sample_interactive_prop};
        use std::f32::consts::TAU;

        let t = self.water_bowl.elapsed_ms as f32 / 1000.0;
        let mut pose = match self.water_bowl.phase {
            WaterBowlPhase::Hidden => return None,
            WaterBowlPhase::Approaching => {
                let u = (self.water_bowl.elapsed_ms as f32 / WATER_BOWL_APPROACH_MS as f32)
                    .clamp(0.0, 1.0);
                let ease = u * u * (3.0 - 2.0 * u);
                Pose {
                    mode: BodyMode::Stand,
                    emotion: Emotion::Curious,
                    body_dx: -10.0 * ease,
                    body_dy: 4.5 * ease,
                    body_squash: 1.0 - 0.06 * ease,
                    spine_arch: 0.12 * ease,
                    body_tilt: 11.5 * ease,
                    head_dx: -ease,
                    head_dy: 13.0 * ease,
                    head_tilt: 19.0 * ease,
                    ear_l: -6.0 * ease,
                    ear_r: -4.0 * ease,
                    eye_open: 0.92 - 0.35 * ease,
                    gaze_x: 0.30,
                    gaze_y: 0.80 * ease,
                    blush: 0.25 * ease,
                    tail_lift: 10.0,
                    tail_wag: (t * 1.2 * TAU).sin() * 9.0,
                    ..Pose::default()
                }
            }
            WaterBowlPhase::Lapping => {
                let (p, _) = sample_interactive_prop(PropKind::WaterBowl, t);
                p
            }
            WaterBowlPhase::Praising => {
                let nod = (t * 1.4 * TAU).sin();
                Pose {
                    mode: BodyMode::Sit,
                    emotion: Emotion::Happy,
                    body_dx: -4.0,
                    body_dy: 1.0,
                    body_tilt: -2.0,
                    head_dy: -1.5,
                    head_tilt: -5.0 + 3.0 * nod,
                    ear_l: 6.0,
                    ear_r: 8.0,
                    eye_open: 0.85,
                    lower_lid: 0.38,
                    gaze_x: 0.18,
                    gaze_y: -0.22,
                    blush: 0.65,
                    tail_lift: 18.0,
                    tail_wag: (t * 1.6 * TAU).sin() * 14.0,
                    ..Pose::default()
                }
            }
        };
        pose.prop = Prop::None;
        pose.collar = self.collar;
        pose.flip = self.water_bowl.facing_left;
        Some(pose.sanitized())
    }
}
