//! 「心情 × 性格」概率互动大脑、自然鼠标逗猫感知与统一原地演出位移锁（ID-85）。

use crate::{affect::AffectChannel, xorshift64};

use super::*;

/// 自然鼠标逗猫的最小有效逻辑距离（逻辑像素）。
pub const HAND_PLAY_MIN_DIST_PX: f32 = 40.0;
/// 自然鼠标逗猫的最大有效逻辑距离（逻辑像素）。
pub const HAND_PLAY_MAX_DIST_PX: f32 = 220.0;
/// 判定鼠标小幅往复晃动所需的最少方向折返次数。
pub const HAND_PLAY_MIN_REVERSALS: u8 = 2;
/// 判定鼠标往复晃动所需的累计逻辑位移下限（逻辑像素）。
pub const HAND_PLAY_MIN_TRAVEL_PX: f32 = 28.0;
/// 晃动采样滑窗超时时长（毫秒）。
const HAND_PLAY_WIGGLE_WINDOW_MS: u64 = 1_400;
/// 两次概率抽样之间的基础冷却时长（毫秒）。
pub const HAND_PLAY_COOLDOWN_MS: u64 = 4_500;
/// 光标静止或移开有效区后自动回落的等待时长（毫秒）。
pub const HAND_PLAY_IDLE_FALLBACK_MS: u64 = 2_500;
/// 单次抬爪轻拍/好奇歪头反应的自然持续上限（毫秒）。
const HAND_PLAY_ACTIVE_MAX_MS: u64 = 3_600;
/// 忽略态（高冷甩尾）短驻留时长（毫秒）。
const HAND_PLAY_IGNORE_MS: u64 = 900;

/// 自然鼠标逗猫的概率响应档位。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum HandPlayReaction {
    /// 未处于逗猫响应中。
    #[default]
    None,
    /// 低意愿/疲倦/饿了：懒得理你（最多轻甩尾/转耳）。
    Ignore,
    /// 中意愿：好奇歪头盯手一会儿。
    TiltWatch,
    /// 高意愿：原地抬爪轻拍 / 小扑朝向光标。
    PawSwipe,
}

impl HandPlayReaction {
    /// 稳定协议字符串标签（`none|ignore|tilt_watch|paw_swipe`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Ignore => "ignore",
            Self::TiltWatch => "tilt_watch",
            Self::PawSwipe => "paw_swipe",
        }
    }
}

/// 供调试窗口遥测与行为决策共用的只读互动画像快照（所有浮点严格有限且限幅 `0.0..=1.0`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngagementSnapshot {
    /// 实时综合互动意愿度（`0.0..=1.0`）。
    pub engagement_willingness: f32,
    /// 实时顽皮度（`0.0..=1.0`）。
    pub playfulness: f32,
    /// 综合心情底分（统筹 `Needs` 与 `Affect`，`0.0..=1.0`）。
    pub mood_score: f32,
    /// 当前有效活泼度归一化值（`0.0..=1.0`）。
    pub lively_norm: f32,
    /// 好奇心归一化值（`0.0..=1.0`）。
    pub curious_norm: f32,
    /// 粘人度归一化值（`0.0..=1.0`）。
    pub affectionate_norm: f32,
    /// 当前自然鼠标逗猫的响应档位。
    pub hand_play_reaction: HandPlayReaction,
    /// 当前是否正处于自然鼠标逗猫响应态（`TiltWatch` 或 `PawSwipe`）。
    pub hand_play_active: bool,
    /// 当前是否处于原地演出位移锁激活态。
    pub stationary_lock: bool,
}

/// `World` 内部持有的自然鼠标逗猫状态机（纯确定性 `xorshift64`，零外部依赖）。
#[derive(Debug, Clone)]
pub(super) struct HandPlayState {
    rng: u64,
    reaction: HandPlayReaction,
    active_ms: u64,
    cooldown_ms: u64,
    still_or_away_ms: u64,
    wiggle_age_ms: u64,
    reversals: u8,
    travel_px: f32,
    last_dir: i8,
    last_cursor_logical: Option<(f32, f32)>,
    owns_look: bool,
}

impl HandPlayState {
    pub(super) fn new(seed: u64) -> Self {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let mixed = z ^ (z >> 31);
        Self {
            rng: if mixed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                mixed
            },
            reaction: HandPlayReaction::None,
            active_ms: 0,
            cooldown_ms: 0,
            still_or_away_ms: 0,
            wiggle_age_ms: 0,
            reversals: 0,
            travel_px: 0.0,
            last_dir: 0,
            last_cursor_logical: None,
            owns_look: false,
        }
    }

    fn next_unit_f32(&mut self) -> f32 {
        let r = xorshift64(&mut self.rng);
        ((r >> 11) as f64 / ((1u64 << 53) as f64)) as f32
    }

    fn reset_wiggle(&mut self) {
        self.wiggle_age_ms = 0;
        self.reversals = 0;
        self.travel_px = 0.0;
        self.last_dir = 0;
    }

    fn clear_reaction(&mut self) {
        self.reaction = HandPlayReaction::None;
        self.active_ms = 0;
        self.still_or_away_ms = 0;
        self.owns_look = false;
    }

    fn is_visually_active(&self) -> bool {
        matches!(
            self.reaction,
            HandPlayReaction::TiltWatch | HandPlayReaction::PawSwipe
        )
    }

    pub(super) fn is_paw_swipe(&self) -> bool {
        self.reaction == HandPlayReaction::PawSwipe
    }
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl World {
    /// 统一「原地演出位移锁」（ID-85）：
    /// 覆盖钻纸箱、晒太阳、猫抓板、小水碗舔水/表扬、入窝蜷睡、投喂吃零食与呼吸引导。
    pub fn has_stationary_activity_lock(&self) -> bool {
        let bowl_phase = self.water_bowl_snapshot().phase;
        let bowl_locked = matches!(
            bowl_phase,
            WaterBowlPhase::Lapping | WaterBowlPhase::Praising
        );
        self.peek_box_active()
            || self.sunbath_active()
            || self.scratch_break_active()
            || bowl_locked
            || self.nest_occupied()
            || self.treat_active()
            || self.breathing_active()
    }

    /// 被用户拖拽或窗口失撑掉落时，立即安全取消全部原地演出并解除位移锁。
    pub(super) fn cancel_stationary_activities(&mut self) {
        self.exit_peek_box_safely();
        self.exit_treat_safely();
        self.exit_env_act_safely();
        self.exit_water_bowl_safely();
        self.leave_nest_gracefully();
        self.exit_breathing_safely();
        self.exit_hand_play_safely();
    }

    /// 导出只读「心情 × 性格」互动画像快照（供调试窗口遥测与行为决策共用，融入 L4 `CapabilityView` 与社交电量过载门控）。
    pub fn engagement_snapshot(&self) -> EngagementSnapshot {
        let needs = self.stats.needs();
        let p = self.personality.sanitized();
        let cap = self.capability_view();
        let lively_norm = clamp01(cap.effective_lively / 100.0);
        let curious_norm = clamp01(p.curious / 100.0);
        let affectionate_norm = clamp01(p.affectionate / 100.0);

        let happy_norm = clamp01(needs.happiness / 100.0);
        let hunger_pen = clamp01((needs.hunger - 55.0).max(0.0) / 45.0) * 0.35;
        let fatigue_pen = clamp01((needs.fatigue - 50.0).max(0.0) / 50.0) * 0.40;
        let mood_score = clamp01(
            0.55 * happy_norm + 0.35 * clamp01(self.affect.joy)
                - 0.45 * clamp01(self.affect.fear)
                - 0.45 * clamp01(self.affect.anger)
                - hunger_pen
                - fatigue_pen,
        );

        let social_damp = if cap.overstimulated { 0.35 } else { 1.0 };
        let engagement_willingness = clamp01(
            (0.38 * mood_score
                + 0.30 * lively_norm
                + 0.18 * affectionate_norm
                + 0.14 * curious_norm)
                * social_damp,
        );
        let playfulness =
            clamp01((0.42 * mood_score + 0.36 * lively_norm + 0.22 * curious_norm) * social_damp);

        let blocked = self.hand_play_blocked();
        let hand_play_reaction = if blocked {
            HandPlayReaction::None
        } else {
            self.hand_play.reaction
        };

        EngagementSnapshot {
            engagement_willingness,
            playfulness,
            mood_score,
            lively_norm,
            curious_norm,
            affectionate_norm,
            hand_play_reaction,
            hand_play_active: !blocked && self.hand_play.is_visually_active(),
            stationary_lock: self.has_stationary_activity_lock(),
        }
    }

    /// 自然鼠标逗猫静默与安全门控：免打扰、全屏、密码框/捂眼、专注静默、睡眠、开箱/退场、物理态或已有独占演出。
    pub(super) fn hand_play_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.pomodoro.is_quiet_focus()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.current == Behavior::Sleep
            || self.behavior.is_physical()
            || self.has_stationary_activity_lock()
            || self.yarn_active()
            || self.laser_active()
    }

    /// 安全退出自然鼠标逗猫并释放其持有的注视覆写。
    pub(super) fn exit_hand_play_safely(&mut self) {
        if self.hand_play.owns_look {
            self.explicit_look = None;
        }
        self.hand_play.clear_reaction();
        self.hand_play.reset_wiggle();
    }

    fn cursor_in_hand_play_zone(&self, cursor: Point) -> Option<(f32, f32, f32)> {
        let scale = safe_scale(self.scale);
        let cx = cursor.x as f32 / scale;
        let cy = cursor.y as f32 / scale;
        let head = self.head_center();
        let hx = head.x as f32 / scale;
        let hy = head.y as f32 / scale;
        let dx = cx - hx;
        let dy = cy - hy;
        let dist = dx.hypot(dy);
        if dist.is_finite()
            && (HAND_PLAY_MIN_DIST_PX..=HAND_PLAY_MAX_DIST_PX).contains(&dist)
            && dy.abs() <= 160.0
        {
            Some((cx, cy, dx))
        } else {
            None
        }
    }

    /// 每次收到 `Event::Cursor` 时记录小幅往复晃动特征，供 `tick_hand_play` 概率抽样。
    pub(super) fn note_hand_play_cursor(&mut self, pos: Point) {
        if self.hand_play_blocked() {
            self.hand_play.reset_wiggle();
            return;
        }
        let Some((cx, cy, _)) = self.cursor_in_hand_play_zone(pos) else {
            self.hand_play.last_cursor_logical = None;
            return;
        };
        if let Some((px, py)) = self.hand_play.last_cursor_logical {
            let dx = cx - px;
            let dy = cy - py;
            let step = dx.hypot(dy);
            if step.is_finite() && (3.0..=260.0).contains(&step) {
                self.hand_play.still_or_away_ms = 0;
                self.hand_play.wiggle_age_ms = 0;
                self.hand_play.travel_px = (self.hand_play.travel_px + step).min(800.0);
                let dir: i8 = if dx.abs() >= dy.abs() {
                    if dx > 2.5 {
                        1
                    } else if dx < -2.5 {
                        -1
                    } else {
                        0
                    }
                } else if dy > 2.5 {
                    2
                } else if dy < -2.5 {
                    -2
                } else {
                    0
                };
                if dir != 0 {
                    if self.hand_play.last_dir != 0 && self.hand_play.last_dir != dir {
                        self.hand_play.reversals = self.hand_play.reversals.saturating_add(1);
                    }
                    self.hand_play.last_dir = dir;
                }
            }
        }
        self.hand_play.last_cursor_logical = Some((cx, cy));
    }

    /// 每拍推进自然鼠标逗猫的冷却、概率抽样与静止/移开 2.5s 自动回落。
    pub(super) fn tick_hand_play(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if self.hand_play_blocked() {
            self.exit_hand_play_safely();
            return Vec::new();
        }
        self.hand_play.cooldown_ms = self.hand_play.cooldown_ms.saturating_sub(dt_ms);
        self.hand_play.wiggle_age_ms = self.hand_play.wiggle_age_ms.saturating_add(dt_ms);
        if self.hand_play.wiggle_age_ms > HAND_PLAY_WIGGLE_WINDOW_MS {
            self.hand_play.reset_wiggle();
        }

        let cursor = self.cursor.or(self.perception.cursor);
        let in_zone = cursor.and_then(|c| self.cursor_in_hand_play_zone(c));

        if self.hand_play.reaction != HandPlayReaction::None {
            self.hand_play.active_ms = self.hand_play.active_ms.saturating_add(dt_ms);
            if in_zone.is_none() {
                self.hand_play.still_or_away_ms =
                    self.hand_play.still_or_away_ms.saturating_add(dt_ms);
            } else {
                // 光标停留在有效区内但不再移动时同样累计静止时间，超过 2.5s 丝滑回落。
                self.hand_play.still_or_away_ms =
                    self.hand_play.still_or_away_ms.saturating_add(dt_ms);
            }
            let max_ms = if self.hand_play.reaction == HandPlayReaction::Ignore {
                HAND_PLAY_IGNORE_MS
            } else {
                HAND_PLAY_ACTIVE_MAX_MS
            };
            if self.hand_play.still_or_away_ms >= HAND_PLAY_IDLE_FALLBACK_MS
                || self.hand_play.active_ms >= max_ms
            {
                if self.hand_play.owns_look {
                    self.explicit_look = None;
                }
                self.hand_play.clear_reaction();
                return vec![Effect::Present];
            }
            if let Some(c) = cursor
                && self.hand_play.is_visually_active()
            {
                self.explicit_look = Some(c);
                self.hand_play.owns_look = true;
            }
            return Vec::new();
        }

        // 尚未触发响应：检查是否满足小幅往复晃动 + 冷却就绪，按「顽皮度 × 好奇心」概率抽样。
        let Some((_, _, dx)) = in_zone else {
            return Vec::new();
        };
        if self.hand_play.cooldown_ms > 0
            || self.hand_play.reversals < HAND_PLAY_MIN_REVERSALS
            || self.hand_play.travel_px < HAND_PLAY_MIN_TRAVEL_PX
        {
            return Vec::new();
        }
        self.hand_play.reset_wiggle();

        let snap = self.engagement_snapshot();
        let score = clamp01(snap.playfulness * (0.45 + 0.55 * snap.curious_norm));
        let roll = self.hand_play.next_unit_f32();
        // 冷却随低顽皮度适度拉长，避免高冷猫反复重掷。
        let cool_scale = 1.0 + (1.0 - snap.playfulness) * 0.65;
        self.hand_play.cooldown_ms = ((HAND_PLAY_COOLDOWN_MS as f32) * cool_scale).round() as u64;
        self.hand_play.active_ms = 0;
        self.hand_play.still_or_away_ms = 0;

        let mut effects = Vec::new();
        let swipe_prob = score * 0.62;
        let watch_prob = (score * 0.88).min(0.92);
        if score >= 0.48 && roll < swipe_prob {
            self.hand_play.reaction = HandPlayReaction::PawSwipe;
            self.behavior.facing_left = dx < 0.0;
            if let Some(c) = cursor {
                self.explicit_look = Some(c);
                self.hand_play.owns_look = true;
            }
            let dir = if dx < 0.0 { -1.0 } else { 1.0 };
            self.apply_modulated_affect(AffectChannel::Joy, 0.14);
            let (_, social_fx) = self.drain_social_play(now);
            effects.extend(social_fx);
            effects.extend(self.record_play_trust_and_habit(
                Some(crate::stats::bonding::PlayTrustKind::HandPlay),
                None,
                now,
            ));
            self.metabolic.record_active_kcal(6.0);
            self.rig_blender.apply_impulse(dir * 52.0, -48.0, 7.0);
            if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.52, now) {
                effects.push(snd);
            }
            effects.push(Effect::Present);
        } else if score >= 0.22 && roll < watch_prob {
            self.hand_play.reaction = HandPlayReaction::TiltWatch;
            self.behavior.facing_left = dx < 0.0;
            if let Some(c) = cursor {
                self.explicit_look = Some(c);
                self.hand_play.owns_look = true;
            }
            self.affect.apply_impulse(AffectChannel::Joy, 0.06);
            effects.extend(self.record_play_trust_and_habit(
                Some(crate::stats::bonding::PlayTrustKind::HandPlay),
                None,
                now,
            ));
            self.rig_blender.apply_impulse(0.0, 22.0, 4.0);
            effects.push(Effect::Present);
        } else {
            self.hand_play.reaction = HandPlayReaction::Ignore;
            // 低意愿或抽中忽略：最多轻甩一下尾巴，不强迫转向或发声。
            self.rig_blender.apply_impulse(14.0, 8.0, 2.0);
        }
        effects
    }
}
