//! 「摸头呼噜」连抚节奏反馈与敏感区差异反应状态机（ID-52）：区分头/下巴/背舒适区渐进式呼噜与尾巴/肚皮敏感区真猫小脾气反应。

use crate::{
    affect::AffectChannel,
    behavior::MicroId,
    stats::bonding::{BellyBoundary, TailReaction, TrustEvent},
};

use super::*;

/// 进入渐进式呼噜态所需的连续轻抚时长阈值（毫秒）。
pub const PET_PURR_START_MS: u64 = 450;
/// 进入渐进式呼噜态所需的累计移动行程阈值（逻辑像素）。
pub const PET_PURR_MIN_DIST_PX: f32 = 28.0;
/// 视为处于呼噜态的最低强度阈值。
pub const PET_PURR_ACTIVE_THRESHOLD: f32 = 0.20;
/// 连续呼噜期间触发 `SoundCue::Purr` 的节拍间隔（毫秒）。
pub const PET_PURR_SOUND_INTERVAL_MS: u64 = 2_200;
/// 连续呼噜期间平滑增长喜悦与亲密值的节拍间隔（毫秒）。
pub const PET_PURR_REWARD_INTERVAL_MS: u64 = 1_800;
/// 两次光标移动被视为同一连抚节奏的最大静默窗口（毫秒）。
const PET_STROKE_WINDOW_MS: u64 = 650;
/// 敏感区（尾巴/肚皮）持续招惹触发小脾气反应的时长阈值（毫秒）。
pub const PET_SENSITIVE_TRIGGER_MS: u64 = 320;
/// 敏感区（尾巴/肚皮）累计滑动招惹触发反应的行程阈值（逻辑像素）。
pub const PET_SENSITIVE_DIST_PX: f32 = 20.0;
/// 敏感区抗议冷却时长（毫秒），防止连续刷屏与过度烦躁。
pub const PET_SENSITIVE_COOLDOWN_MS: u64 = 8_000;

/// 光标相对猫体的归一化抚摸分区。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PetZone {
    /// 头顶与耳后（舒适区）。
    Head,
    /// 下巴与腮边（最爱舒适区）。
    Chin,
    /// 后背与肩胛（舒适区）。
    Back,
    /// 柔软肚皮（敏感禁区）。
    Belly,
    /// 尾巴（敏感禁区）。
    Tail,
}

impl PetZone {
    /// 是否属于喜欢被轻抚的舒适区。
    pub const fn is_comfort(self) -> bool {
        matches!(self, PetZone::Head | PetZone::Chin | PetZone::Back)
    }

    /// 是否属于容易触发小脾气的敏感区。
    pub const fn is_sensitive(self) -> bool {
        matches!(self, PetZone::Belly | PetZone::Tail)
    }

    /// 稳定协议与日志标签。
    pub const fn as_str(self) -> &'static str {
        match self {
            PetZone::Head => "head",
            PetZone::Chin => "chin",
            PetZone::Back => "back",
            PetZone::Belly => "belly",
            PetZone::Tail => "tail",
        }
    }
}

/// 供姿态、控制面或测试查询的只读抚摸与呼噜状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PettingStatus {
    /// 当前光标命中的猫体分区（未停留在猫身上时为 `None`）。
    pub zone: Option<PetZone>,
    /// 渐进式呼噜强度（`0.0..=1.0`）。
    pub purr_intensity: f32,
    /// 当前是否已进入明显呼噜态。
    pub purring: bool,
    /// 本次舒适区连抚累计时长（毫秒）。
    pub stroke_ms: u64,
    /// 本次舒适区连抚累计行程（逻辑像素）。
    pub stroke_distance_px: f32,
    /// 累计舒适区呼噜节拍次数。
    pub comfort_purr_count: u32,
    /// 累计敏感区小脾气抗议次数。
    pub sensitive_protest_count: u32,
}

/// 根据光标在猫窗口内的归一化坐标与当前朝向划分抚摸分区。
/// `facing_left = false` 表示猫朝右（头部在右侧），`true` 表示朝左（头部在左侧）。
pub fn classify_pet_zone(cursor: Point, window: Rect, facing_left: bool) -> PetZone {
    let w = window.w.max(1) as f32;
    let h = window.h.max(1) as f32;
    let nx = ((i64::from(cursor.x) - i64::from(window.x)) as f32 / w).clamp(0.0, 1.0);
    let ny = ((i64::from(cursor.y) - i64::from(window.y)) as f32 / h).clamp(0.0, 1.0);
    // 归一化到猫体局部前向坐标：fx=1.0 为头部前端，fx=0.0 为尾部后端。
    let fx = if facing_left { 1.0 - nx } else { nx };
    if fx >= 0.56 && ny < 0.44 {
        PetZone::Head
    } else if fx >= 0.56 && ny < 0.64 {
        PetZone::Chin
    } else if fx < 0.28 && ny >= 0.36 {
        PetZone::Tail
    } else if fx >= 0.28 && ny >= 0.66 {
        PetZone::Belly
    } else {
        PetZone::Back
    }
}

/// `World` 内部持有的连抚呼噜与敏感区状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct PettingState {
    zone: Option<PetZone>,
    last_cursor: Option<Point>,
    last_move_ms: Option<MonoMs>,
    stroke_ms: u64,
    stroke_distance_px: f32,
    sensitive_ms: u64,
    sensitive_distance_px: f32,
    purr_intensity: f32,
    last_purr_sound_at: Option<MonoMs>,
    last_purr_reward_at: Option<MonoMs>,
    last_protest_at: Option<MonoMs>,
    comfort_purr_count: u32,
    sensitive_protest_count: u32,
    rough_stroke: bool,
    session_active: bool,
}

impl PettingState {
    pub(super) fn new() -> Self {
        Self {
            zone: None,
            last_cursor: None,
            last_move_ms: None,
            stroke_ms: 0,
            stroke_distance_px: 0.0,
            sensitive_ms: 0,
            sensitive_distance_px: 0.0,
            purr_intensity: 0.0,
            last_purr_sound_at: None,
            last_purr_reward_at: None,
            last_protest_at: None,
            comfort_purr_count: 0,
            sensitive_protest_count: 0,
            rough_stroke: false,
            session_active: false,
        }
    }

    pub(super) fn rough_stroke(&self) -> bool {
        self.rough_stroke
    }

    pub(super) fn purr_intensity(&self) -> f32 {
        self.purr_intensity
    }

    pub(super) fn is_comfort_stroking(&self, now: MonoMs, on_body: bool) -> bool {
        on_body
            && self.zone.is_some_and(PetZone::is_comfort)
            && self
                .last_move_ms
                .is_some_and(|t| now.0.saturating_sub(t.0) <= PET_STROKE_WINDOW_MS)
    }

    fn reset_active_stroke(&mut self) {
        self.zone = None;
        self.last_cursor = None;
        self.stroke_ms = 0;
        self.stroke_distance_px = 0.0;
        self.sensitive_ms = 0;
        self.sensitive_distance_px = 0.0;
        self.rough_stroke = false;
    }

    fn status(&self) -> PettingStatus {
        PettingStatus {
            zone: self.zone,
            purr_intensity: self.purr_intensity,
            purring: self.purr_intensity >= PET_PURR_ACTIVE_THRESHOLD,
            stroke_ms: self.stroke_ms,
            stroke_distance_px: self.stroke_distance_px,
            comfort_purr_count: self.comfort_purr_count,
            sensitive_protest_count: self.sensitive_protest_count,
        }
    }
}

impl World {
    /// 导出只读抚摸分区与呼噜强度状态快照。
    pub fn petting_status(&self) -> PettingStatus {
        self.petting.status()
    }

    /// 是否处于禁止连抚呼噜与敏感区打断的静默/关键状态。
    fn petting_suppressed(&self) -> bool {
        self.perception.has_fullscreen()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.do_not_disturb
            || self.behavior.current == Behavior::Sleep
            || self.behavior.is_physical()
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
            || self.yarn_active()
            || self.scratch_break_active()
    }

    /// 判断给定分区在当前信任、情绪与电量下是否作为舒适区开放。
    pub(super) fn zone_is_comfort(&self, zone: PetZone) -> bool {
        match zone {
            PetZone::Head | PetZone::Chin | PetZone::Back => true,
            PetZone::Belly => self.current_belly_boundary().is_comfort(),
            PetZone::Tail => false,
        }
    }

    fn end_petting_session_if_active(&mut self) {
        if self.petting.session_active {
            self.petting.session_active = false;
            self.trust.end_pet_session();
        }
    }

    /// 在 `Event::Cursor` 到达时更新猫体分区与累计抚摸移动行程。
    pub(super) fn note_petting_cursor(&mut self, pos: Point, on_body: bool) {
        if !on_body || self.petting_suppressed() {
            self.petting.reset_active_stroke();
            self.end_petting_session_if_active();
            return;
        }
        let zone = classify_pet_zone(pos, self.rect(), self.behavior.facing_left);
        let scale = safe_scale(self.scale);
        let moved_px = self.petting.last_cursor.map_or(0.0, |prev| {
            let dx = (i64::from(pos.x) - i64::from(prev.x)) as f32 / scale;
            let dy = (i64::from(pos.y) - i64::from(prev.y)) as f32 / scale;
            dx.hypot(dy)
        });
        let now = self.last_mono.unwrap_or(self.last_tick);
        let dt_move_ms = self
            .petting
            .last_move_ms
            .map_or(0, |prev| now.0.saturating_sub(prev.0));
        if moved_px >= 1.0 {
            let speed_px_s = if dt_move_ms > 0 {
                moved_px / (dt_move_ms as f32 / 1000.0)
            } else {
                0.0
            };
            self.petting.rough_stroke = moved_px >= 90.0 || speed_px_s > 1_200.0;
            self.petting.last_move_ms = Some(now);
            if self.zone_is_comfort(zone) {
                self.petting.stroke_distance_px =
                    (self.petting.stroke_distance_px + moved_px).min(1_000.0);
                self.petting.sensitive_ms = 0;
                self.petting.sensitive_distance_px = 0.0;
            } else {
                self.petting.sensitive_distance_px =
                    (self.petting.sensitive_distance_px + moved_px).min(1_000.0);
                self.petting.stroke_ms = 0;
                self.petting.stroke_distance_px = 0.0;
            }
        }
        self.petting.zone = Some(zone);
        self.petting.last_cursor = Some(pos);
    }

    /// 尝试触发一次敏感区（尾巴/未解锁肚皮）真猫小脾气反应（带冷却防刷屏与信任软化）。
    pub(super) fn try_trigger_sensitive_protest(
        &mut self,
        zone: PetZone,
        now: MonoMs,
    ) -> Vec<Effect> {
        if self.zone_is_comfort(zone) || self.petting_suppressed() {
            return Vec::new();
        }
        if let Some(last) = self.petting.last_protest_at
            && now.0.saturating_sub(last.0) < PET_SENSITIVE_COOLDOWN_MS
        {
            return Vec::new();
        }
        self.petting.last_protest_at = Some(now);
        self.petting.sensitive_protest_count =
            self.petting.sensitive_protest_count.saturating_add(1);
        self.petting.sensitive_ms = 0;
        self.petting.sensitive_distance_px = 0.0;
        self.petting.purr_intensity = 0.0;
        self.petting.stroke_ms = 0;
        self.petting.stroke_distance_px = 0.0;
        self.end_petting_session_if_active();

        let gentle_tail =
            zone == PetZone::Tail && self.trust.tail_reaction() == TailReaction::GentlePullAway;
        let (anger_delta, dodge_mag, dodge_y, micro, sound_gain) = if gentle_tail {
            (0.08, 20.0, -25.0, MicroId::TailTipFlick, 0.42)
        } else {
            (0.22, 48.0, -65.0, MicroId::EarFlatten, 0.58)
        };
        self.apply_modulated_affect(AffectChannel::Anger, anger_delta);
        let dodge_x = if self.behavior.facing_left {
            dodge_mag
        } else {
            -dodge_mag
        };
        self.rig_blender.apply_impulse(dodge_x, dodge_y, 9.0);
        if self.behavior.force_micro(micro, None).is_ok() {
            self.current_rig = None;
        }

        let mut effects = self.apply_trust_event(TrustEvent::SensitiveProtest, now);
        if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, sound_gain, now) {
            effects.push(snd);
        }
        if !self.perception.is_quiet() && !self.pomodoro.is_quiet_focus() && !self.do_not_disturb {
            let text = match zone {
                PetZone::Tail if gentle_tail => "尾巴轻轻碰一下就好喵~",
                PetZone::Tail => "尾巴不许乱捏！",
                PetZone::Belly => "肚皮是禁区喵！",
                _ => "轻点呀喵！",
            };
            effects.push(Effect::Speak {
                text: text.to_string(),
                ms: 2_400,
                reason: Reason::Petted {
                    action: Action::Pet,
                },
            });
        }
        effects
    }

    /// 每拍推进连抚呼噜升温/衰减与敏感区持续招惹检测。
    pub(super) fn tick_petting(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        let dt = (dt_ms as f32 / 1000.0).min(0.25);
        if self.petting_suppressed() {
            self.petting.reset_active_stroke();
            self.end_petting_session_if_active();
            self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.9).max(0.0);
            return Vec::new();
        }
        if !self.on_body {
            self.petting.reset_active_stroke();
            self.end_petting_session_if_active();
            self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.45).max(0.0);
            return Vec::new();
        }

        let Some(zone) = self.petting.zone else {
            self.end_petting_session_if_active();
            self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.45).max(0.0);
            return Vec::new();
        };
        let recently_moved = self
            .petting
            .last_move_ms
            .is_some_and(|t| now.0.saturating_sub(t.0) <= PET_STROKE_WINDOW_MS);

        let belly_comfort_rate = if zone == PetZone::Belly {
            match self.current_belly_boundary() {
                BellyBoundary::Comfort { purr_rate } => Some(purr_rate),
                BellyBoundary::Forbidden { protest_ms } => {
                    self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.9).max(0.0);
                    if recently_moved {
                        self.petting.sensitive_ms = self.petting.sensitive_ms.saturating_add(dt_ms);
                    }
                    if self.petting.sensitive_ms >= protest_ms
                        || self.petting.sensitive_distance_px >= PET_SENSITIVE_DIST_PX
                    {
                        return self.try_trigger_sensitive_protest(zone, now);
                    }
                    return Vec::new();
                }
                BellyBoundary::Cautious { protest_ms } => {
                    self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.9).max(0.0);
                    if recently_moved {
                        self.petting.sensitive_ms = self.petting.sensitive_ms.saturating_add(dt_ms);
                    }
                    if self.petting.sensitive_ms >= protest_ms {
                        return self.try_trigger_sensitive_protest(zone, now);
                    }
                    return Vec::new();
                }
            }
        } else {
            None
        };

        if zone == PetZone::Tail {
            self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.9).max(0.0);
            if recently_moved {
                self.petting.sensitive_ms = self.petting.sensitive_ms.saturating_add(dt_ms);
            }
            if self.petting.sensitive_ms >= PET_SENSITIVE_TRIGGER_MS
                || self.petting.sensitive_distance_px >= PET_SENSITIVE_DIST_PX
            {
                return self.try_trigger_sensitive_protest(zone, now);
            }
            return Vec::new();
        }

        // 舒适区（头 / 下巴 / 背 / 信任解锁肚皮）：连续轻抚消耗社交电量，未过载时升温进入渐进式呼噜态。
        let mut effects = Vec::new();
        if recently_moved {
            self.petting.session_active = true;
            let was_over = self.social_battery.overstimulated;
            let (_, social_fx) = self.drain_social_petting(dt_ms, now);
            effects.extend(social_fx);
            if self.social_battery.overstimulated {
                if was_over {
                    self.bio_phase2.on_force_pet();
                    effects.extend(self.apply_trust_event(TrustEvent::OverstimulatedForcePet, now));
                }
                self.petting.purr_intensity = (self.petting.purr_intensity - dt * 1.2).max(0.0);
                self.petting.stroke_ms = 0;
                self.petting.stroke_distance_px = 0.0;
                return effects;
            }
            self.petting.stroke_ms = self.petting.stroke_ms.saturating_add(dt_ms);
            if self.petting.stroke_ms >= PET_PURR_START_MS
                && self.petting.stroke_distance_px >= PET_PURR_MIN_DIST_PX
            {
                let ramp_rate = match zone {
                    PetZone::Chin => 0.85,
                    PetZone::Head => 0.72,
                    PetZone::Back => 0.58,
                    PetZone::Belly => belly_comfort_rate.unwrap_or(0.0),
                    PetZone::Tail => 0.0,
                };
                self.petting.purr_intensity =
                    (self.petting.purr_intensity + dt * ramp_rate).min(1.0);
            }
        } else {
            self.petting.purr_intensity = (self.petting.purr_intensity - dt * 0.35).max(0.0);
            if self.petting.purr_intensity <= 0.01 {
                self.petting.stroke_ms = 0;
                self.petting.stroke_distance_px = 0.0;
                self.end_petting_session_if_active();
            }
        }

        if self.petting.purr_intensity >= PET_PURR_ACTIVE_THRESHOLD
            && !self.social_battery.overstimulated
        {
            let sound_due = self
                .petting
                .last_purr_sound_at
                .is_none_or(|t| now.0.saturating_sub(t.0) >= PET_PURR_SOUND_INTERVAL_MS);
            if sound_due {
                let gain = 0.45 + 0.33 * self.petting.purr_intensity;
                if let Some(snd) = self.try_emit_sound(SoundCue::Purr, gain, now) {
                    self.petting.last_purr_sound_at = Some(now);
                    self.petting.comfort_purr_count =
                        self.petting.comfort_purr_count.saturating_add(1);
                    effects.push(snd);
                }
            }
            let reward_due = self
                .petting
                .last_purr_reward_at
                .is_none_or(|t| now.0.saturating_sub(t.0) >= PET_PURR_REWARD_INTERVAL_MS);
            if reward_due {
                self.petting.last_purr_reward_at = Some(now);
                self.stats.apply(Action::Pet);
                self.apply_modulated_affect(
                    AffectChannel::Joy,
                    0.08 + 0.10 * self.petting.purr_intensity,
                );
                self.rig_blender
                    .apply_impulse(0.0, 28.0 * self.petting.purr_intensity, 4.0);
                effects.extend(self.apply_trust_event(TrustEvent::ComfortPurr, now));
                effects.extend(self.sample_circadian_on_interaction());
            }
        }

        effects
    }

    /// 呼噜期间叠加惬意眯眼、微扬下巴与放松垂耳的柔和姿态调制。
    pub(super) fn apply_petting_pose(&self, pose: &mut crate::pose::Pose) {
        let p = self.petting.purr_intensity();
        if p <= 0.02 || self.petting_suppressed() {
            return;
        }
        pose.eye_open = pose.eye_open.min((1.0 - p * 0.72).clamp(0.18, 1.0));
        pose.head_tilt += p * 4.5;
        pose.ear_l -= p * 2.5;
        pose.ear_r -= p * 2.5;
        pose.tail_lift += p * 8.0;
    }
}
