//! 长期信任与依恋边界模型（Phase 2 Track 5）：维护慢速信任曲线、单日增量封顶、事件冷却与渐进式触碰边界。

use crate::time::{LocalDay, MonoMs};

/// 信任值域与成长节奏默认常量。
pub const TRUST_MIN: f32 = 0.0;
pub const TRUST_MAX: f32 = 100.0;
pub const TRUST_INITIAL: f32 = 35.0;
pub const DEFAULT_GROWTH_PACE: f32 = 5.0;
pub const TRUST_DAILY_CAP_MIN: f32 = 2.5;
pub const TRUST_DAILY_CAP_MAX: f32 = 5.0;

/// 事件触发与冷却门槛（毫秒 / 生理阈值）。
pub const TRUST_FEED_HUNGRY_MIN_HUNGER: f32 = 45.0;
pub const TRUST_RESPECT_BOUNDARY_MS: u64 = 60_000;
pub const TRUST_DAILY_COMPANY_MS: u64 = 2 * 3_600_000;
pub const TRUST_PLAY_COOLDOWN_MS: u64 = 15 * 60_000;
pub const TRUST_SENSITIVE_PROTEST_COOLDOWN_MS: u64 = 8_000;
pub const TRUST_FORCE_PET_COOLDOWN_MS: u64 = 30_000;

/// 长期离线衰减与双保底常量（超出 24h 后 -0.20/天，不低于峰值 60% 或 20.0）。
pub const TRUST_OFFLINE_GRACE_HOURS: f32 = 24.0;
pub const TRUST_OFFLINE_DECAY_PER_DAY: f32 = 0.20;
pub const TRUST_OFFLINE_PEAK_FLOOR_RATIO: f32 = 0.60;
pub const TRUST_OFFLINE_ABS_FLOOR: f32 = 20.0;

/// 肚皮、尾巴与被拎起边界阈值与倍率。
pub const TRUST_BELLY_CAUTIOUS_THRESHOLD: f32 = 55.0;
pub const TRUST_BELLY_UNLOCK_THRESHOLD: f32 = 78.0;
pub const TRUST_BELLY_MAX_ANGER: f32 = 0.20;
pub const BELLY_FORBIDDEN_PROTEST_MS: u64 = 320;
pub const BELLY_CAUTIOUS_PROTEST_MS: u64 = 900;
pub const BELLY_UNLOCKED_PURR_RATE: f32 = 0.65;
pub const TRUST_TAIL_SOFTEN_THRESHOLD: f32 = 75.0;
pub const TRUST_HELD_RELAX_THRESHOLD: f32 = 65.0;
pub const HELD_CURL_TRUST_MULT: f32 = 1.45;
pub const HELD_STRUGGLE_TRUST_MULT: f32 = 0.60;

/// 陪玩信任增益的 4 类独立冷却通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayTrustKind {
    Laser,
    YarnBall,
    PeekBox,
    HandPlay,
}

impl PlayTrustKind {
    const COUNT: usize = 4;

    const fn index(self) -> usize {
        match self {
            Self::Laser => 0,
            Self::YarnBall => 1,
            Self::PeekBox => 2,
            Self::HandPlay => 3,
        }
    }

    /// 稳定协议键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Laser => "laser",
            Self::YarnBall => "yarn_ball",
            Self::PeekBox => "peek_box",
            Self::HandPlay => "hand_play",
        }
    }
}

/// 影响长期信任的 10 类离散与离线事件。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrustEvent {
    /// 饿时亲手喂主食（`hunger >= 45` 且主食吃下，`+0.45`）。
    FeedHungry,
    /// 一起喝水 / 喂水（自主兜底不触发，`+0.25`）。
    DrinkTogether,
    /// 舒适区完整呼噜（未触发过刺激，每次连抚最多 1 次，`+0.35`）。
    ComfortPurr,
    /// 陪玩互动（同类玩法 15 分钟冷却，`+0.30`）。
    PlayInteract(PlayTrustKind),
    /// 尊重边界奖励（因过刺激走开理毛后 `>= 60s` 不强追，`+0.25`）。
    RespectBoundary,
    /// 日常陪伴（当日在线满 2 小时且无粗暴事件，每日 1 次，`+0.40`）。
    DailyCompany,
    /// 招惹敏感区抗议（8 秒冷却，`-0.80`）。
    SensitiveProtest,
    /// 拎起剧烈摇晃受惊（每次拎起最多扣 1 次，`-1.20`）。
    DragShake,
    /// 过刺激期间强行追摸（30 秒冷却，`-0.50`）。
    OverstimulatedForcePet,
    /// 长期离线衰减（离线超 24h 后 `-0.20/天`，带峰值 60% 与 20.0 双保底）。
    OfflineDecay { elapsed_hours: f32 },
}

impl TrustEvent {
    /// 稳定英文 `snake_case` 审计日志原因键名。
    pub const fn reason_key(self) -> &'static str {
        match self {
            Self::FeedHungry => "feed_hungry",
            Self::DrinkTogether => "drink_together",
            Self::ComfortPurr => "comfort_purr",
            Self::PlayInteract(_) => "play_interact",
            Self::RespectBoundary => "respect_boundary",
            Self::DailyCompany => "daily_company",
            Self::SensitiveProtest => "sensitive_protest",
            Self::DragShake => "drag_shake",
            Self::OverstimulatedForcePet => "overstimulated_force_pet",
            Self::OfflineDecay { .. } => "offline_decay",
        }
    }

    /// 事件在无护栏截断时的名义信任增量。
    pub fn raw_delta(self) -> f32 {
        match self {
            Self::FeedHungry => 0.45,
            Self::DrinkTogether => 0.25,
            Self::ComfortPurr => 0.35,
            Self::PlayInteract(_) => 0.30,
            Self::RespectBoundary => 0.25,
            Self::DailyCompany => 0.40,
            Self::SensitiveProtest => -0.80,
            Self::DragShake => -1.20,
            Self::OverstimulatedForcePet => -0.50,
            Self::OfflineDecay { elapsed_hours } => {
                if !elapsed_hours.is_finite() || elapsed_hours <= TRUST_OFFLINE_GRACE_HOURS {
                    0.0
                } else {
                    let excess_days = (elapsed_hours - TRUST_OFFLINE_GRACE_HOURS) / 24.0;
                    -(excess_days * TRUST_OFFLINE_DECAY_PER_DAY)
                }
            }
        }
    }
}

/// 信任事件被护栏拦截或截断的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustBlockReason {
    Cooldown,
    SessionAlreadyRewarded,
    HoldAlreadyPenalized,
    DailyAlreadyAwarded,
    RoughEventToday,
    DailyCapReached,
    OfflineFloorOrGrace,
    BoundaryClamped,
}

/// 单次信任事件评估结果，供 `target = "bio"` 审计日志与里程碑消费。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrustDeltaOutcome {
    pub reason: &'static str,
    pub before: f32,
    pub after: f32,
    pub delta: f32,
    pub daily_gain_used: f32,
    pub daily_cap: f32,
    pub blocked: Option<TrustBlockReason>,
    /// 本次变化是否首次跨越 `78.0` 触发肚皮解锁纪念事件。
    pub belly_first_unlocked: bool,
}

impl TrustDeltaOutcome {
    /// 是否发生了实际信任值变动。
    pub fn changed(&self) -> bool {
        self.delta.abs() > 1e-6
    }

    /// 格式化为 Phase 2 §6.3 约定的 `target = "bio"` 紧凑键值日志行。
    pub fn format_bio_log(&self) -> String {
        format!(
            "event=trust_delta reason={} trust={:.2}->{:.2}({:+.2}) daily={:.2}/{:.2}",
            self.reason, self.before, self.after, self.delta, self.daily_gain_used, self.daily_cap
        )
    }
}

/// 肚皮触碰边界的当前状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BellyBoundary {
    /// 经典禁区（`trust < 55` 或解锁后因粗暴/过刺激/电量见底收回）。
    Forbidden { protest_ms: u64 },
    /// 过渡试探期（`55 <= trust < 78`，先观望不立刻炸毛）。
    Cautious { protest_ms: u64 },
    /// 信任解锁舒适区（`trust >= 78` 且情绪平和、非过刺激、非粗暴）。
    Comfort { purr_rate: f32 },
}

impl BellyBoundary {
    /// 当前肚皮是否作为舒适区开放。
    pub const fn is_comfort(self) -> bool {
        matches!(self, Self::Comfort { .. })
    }

    /// 若当前不允许放松抚摸，返回对应的抗议触发时长（毫秒）。
    pub const fn protest_ms(self) -> Option<u64> {
        match self {
            Self::Forbidden { protest_ms } | Self::Cautious { protest_ms } => Some(protest_ms),
            Self::Comfort { .. } => None,
        }
    }
}

/// 尾巴敏感区的差异化反应强度（`trust < 75` 炸毛怒拍，`>= 75` 轻抽回）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TailReaction {
    FierceSwat,
    GentlePullAway,
}

/// 被拎起状态下的行为权重调制倍率。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldWeightMod {
    pub curl_mult: f32,
    pub struggle_mult: f32,
}

/// 按 `growth_pace` 计算单日信任正向增量上限（`1.0×` 为 `+2.5/天`，`5.0×` 为 `+5.0/天`）。
pub fn daily_trust_cap(growth_pace: f32) -> f32 {
    if !growth_pace.is_finite() {
        return TRUST_DAILY_CAP_MAX;
    }
    (TRUST_DAILY_CAP_MIN * growth_pace.max(0.0).sqrt())
        .clamp(TRUST_DAILY_CAP_MIN, TRUST_DAILY_CAP_MAX)
}

/// 长期信任与边界护栏状态机。
#[derive(Debug, Clone, PartialEq)]
pub struct TrustState {
    trust: f32,
    peak_trust: f32,
    belly_ever_unlocked: bool,
    current_day: Option<LocalDay>,
    daily_gain_used: f32,
    daily_company_awarded: bool,
    rough_event_today: bool,
    purr_rewarded_this_session: bool,
    shake_penalized_this_hold: bool,
    play_last_reward_ms: [Option<MonoMs>; PlayTrustKind::COUNT],
    last_protest_ms: Option<MonoMs>,
    last_force_pet_ms: Option<MonoMs>,
}

impl Default for TrustState {
    fn default() -> Self {
        Self::new()
    }
}

impl TrustState {
    /// 以默认初始信任值（`35.0`）创建状态。
    pub fn new() -> Self {
        Self::from_persisted(TRUST_INITIAL, TRUST_INITIAL)
    }

    /// 从存档恢复信任值与历史峰值，自动执行消毒清洗。
    pub fn from_persisted(trust: f32, peak_trust: f32) -> Self {
        let mut st = Self {
            trust,
            peak_trust,
            belly_ever_unlocked: false,
            current_day: None,
            daily_gain_used: 0.0,
            daily_company_awarded: false,
            rough_event_today: false,
            purr_rewarded_this_session: false,
            shake_penalized_this_hold: false,
            play_last_reward_ms: [None; PlayTrustKind::COUNT],
            last_protest_ms: None,
            last_force_pet_ms: None,
        };
        st.sanitize();
        st.belly_ever_unlocked = st.peak_trust >= TRUST_BELLY_UNLOCK_THRESHOLD;
        st
    }

    /// 清洗非法浮点与越界字段，防止手改存档引发状态异常。
    pub fn sanitize(&mut self) {
        self.trust = finite_clamp(self.trust, TRUST_MIN, TRUST_MAX, TRUST_INITIAL);
        self.peak_trust = finite_clamp(self.peak_trust, self.trust, TRUST_MAX, self.trust);
        self.daily_gain_used = finite_clamp(self.daily_gain_used, 0.0, TRUST_DAILY_CAP_MAX, 0.0);
    }

    pub fn value(&self) -> f32 {
        self.trust
    }

    pub fn peak(&self) -> f32 {
        self.peak_trust
    }

    pub fn daily_gain_used(&self) -> f32 {
        self.daily_gain_used
    }

    pub fn belly_ever_unlocked(&self) -> bool {
        self.belly_ever_unlocked
    }

    /// 调试面板或测试直接覆写信任值，自动钳位并更新历史峰值。
    pub fn set_value(&mut self, value: f32) {
        self.trust = finite_clamp(value, TRUST_MIN, TRUST_MAX, TRUST_INITIAL);
        self.peak_trust = self.peak_trust.max(self.trust);
        if self.trust >= TRUST_BELLY_UNLOCK_THRESHOLD {
            self.belly_ever_unlocked = true;
        }
    }

    /// 结束当前连抚会话，允许下一次完整呼噜再次计入信任。
    pub fn end_pet_session(&mut self) {
        self.purr_rewarded_this_session = false;
    }

    /// 结束当前拎起会话，允许下一次拎起重新判定摇晃惩罚。
    pub fn end_hold_session(&mut self) {
        self.shake_penalized_this_hold = false;
    }

    /// 计算离线衰减的安全保底值（`max(peak_trust * 0.60, 20.0)`）。
    pub fn offline_floor(&self) -> f32 {
        (self.peak_trust * TRUST_OFFLINE_PEAK_FLOOR_RATIO).max(TRUST_OFFLINE_ABS_FLOOR)
    }

    /// 计算按当前 `growth_pace` 距解锁肚皮（`>= 78.0`）最快还需多少天。
    pub fn days_to_belly_unlock(&self, growth_pace: f32) -> u32 {
        if self.trust >= TRUST_BELLY_UNLOCK_THRESHOLD {
            0
        } else {
            ((TRUST_BELLY_UNLOCK_THRESHOLD - self.trust) / daily_trust_cap(growth_pace)).ceil()
                as u32
        }
    }

    /// 评估当前肚皮触碰边界（`trust >= 78.0` 且情绪平和、非过刺激、电量未见底、非粗暴快划时开放为舒适区）。
    pub fn belly_boundary(
        &self,
        anger: f32,
        overstimulated: bool,
        low_social_battery: bool,
        rough_stroke: bool,
    ) -> BellyBoundary {
        let forbidden = BellyBoundary::Forbidden {
            protest_ms: BELLY_FORBIDDEN_PROTEST_MS,
        };
        if self.trust < TRUST_BELLY_CAUTIOUS_THRESHOLD {
            return forbidden;
        }
        if self.trust < TRUST_BELLY_UNLOCK_THRESHOLD {
            return BellyBoundary::Cautious {
                protest_ms: BELLY_CAUTIOUS_PROTEST_MS,
            };
        }
        let calm = anger.is_finite() && anger < TRUST_BELLY_MAX_ANGER;
        if calm && !overstimulated && !low_social_battery && !rough_stroke {
            BellyBoundary::Comfort {
                purr_rate: BELLY_UNLOCKED_PURR_RATE,
            }
        } else {
            forbidden
        }
    }

    /// 快捷判断当前条件下肚皮是否处于解锁舒适区。
    pub fn is_belly_unlocked(
        &self,
        anger: f32,
        overstimulated: bool,
        low_social_battery: bool,
        rough_stroke: bool,
    ) -> bool {
        self.belly_boundary(anger, overstimulated, low_social_battery, rough_stroke)
            .is_comfort()
    }

    /// 评估尾巴敏感区反应强度（始终敏感，高信任时软化）。
    pub fn tail_reaction(&self) -> TailReaction {
        if self.trust >= TRUST_TAIL_SOFTEN_THRESHOLD {
            TailReaction::GentlePullAway
        } else {
            TailReaction::FierceSwat
        }
    }

    /// 评估被拎起时的 `HeldCurl` 与 `ScruffStruggle` 权重倍率。
    pub fn held_weight_mod(&self) -> HeldWeightMod {
        let (curl_mult, struggle_mult) = if self.trust >= TRUST_HELD_RELAX_THRESHOLD {
            (HELD_CURL_TRUST_MULT, HELD_STRUGGLE_TRUST_MULT)
        } else {
            (1.0, 1.0)
        };
        HeldWeightMod {
            curl_mult,
            struggle_mult,
        }
    }

    /// 应用一条信任事件，强制执行单日封顶、冷却、会话去重与离线保底护栏。
    pub fn apply_event(
        &mut self,
        event: TrustEvent,
        day: LocalDay,
        now: MonoMs,
        growth_pace: f32,
    ) -> TrustDeltaOutcome {
        self.roll_day_if_needed(day);
        let cap = daily_trust_cap(growth_pace);
        let before = self.trust;
        let reason = event.reason_key();

        if let Some(blocked) = self.check_guardrails(event, now) {
            return self.blocked_outcome(reason, before, cap, blocked);
        }

        let raw = event.raw_delta();
        if raw > 0.0 {
            self.apply_positive(event, reason, before, raw, now, cap)
        } else if raw < 0.0 {
            self.apply_negative(event, reason, before, raw, now, cap)
        } else {
            let blocked = match event {
                TrustEvent::OfflineDecay { .. } => TrustBlockReason::OfflineFloorOrGrace,
                _ => TrustBlockReason::BoundaryClamped,
            };
            self.blocked_outcome(reason, before, cap, blocked)
        }
    }

    fn apply_positive(
        &mut self,
        event: TrustEvent,
        reason: &'static str,
        before: f32,
        raw: f32,
        now: MonoMs,
        cap: f32,
    ) -> TrustDeltaOutcome {
        let daily_room = (cap - self.daily_gain_used).max(0.0);
        if daily_room <= 1e-6 {
            return self.blocked_outcome(reason, before, cap, TrustBlockReason::DailyCapReached);
        }
        let applied = raw.min(daily_room).min((TRUST_MAX - before).max(0.0));
        if applied <= 1e-6 {
            return self.blocked_outcome(reason, before, cap, TrustBlockReason::BoundaryClamped);
        }
        self.record_event_fired(event, now);
        self.trust = (before + applied).clamp(TRUST_MIN, TRUST_MAX);
        self.daily_gain_used = (self.daily_gain_used + applied).min(cap);
        if self.trust > self.peak_trust {
            self.peak_trust = self.trust;
        }
        let unlocked = !self.belly_ever_unlocked && self.trust >= TRUST_BELLY_UNLOCK_THRESHOLD;
        if unlocked {
            self.belly_ever_unlocked = true;
        }
        self.outcome(reason, before, None, cap, unlocked)
    }

    fn apply_negative(
        &mut self,
        event: TrustEvent,
        reason: &'static str,
        before: f32,
        raw: f32,
        now: MonoMs,
        cap: f32,
    ) -> TrustDeltaOutcome {
        let next = match event {
            TrustEvent::OfflineDecay { .. } => {
                let floor = self.offline_floor();
                if before <= floor {
                    return self.blocked_outcome(
                        reason,
                        before,
                        cap,
                        TrustBlockReason::OfflineFloorOrGrace,
                    );
                }
                (before + raw).max(floor)
            }
            _ => (before + raw).clamp(TRUST_MIN, TRUST_MAX),
        };
        if (next - before).abs() <= 1e-6 {
            return self.blocked_outcome(reason, before, cap, TrustBlockReason::BoundaryClamped);
        }
        self.record_event_fired(event, now);
        self.trust = next;
        self.outcome(reason, before, None, cap, false)
    }

    fn blocked_outcome(
        &self,
        reason: &'static str,
        before: f32,
        cap: f32,
        blocked: TrustBlockReason,
    ) -> TrustDeltaOutcome {
        self.outcome(reason, before, Some(blocked), cap, false)
    }

    fn roll_day_if_needed(&mut self, day: LocalDay) {
        if self.current_day != Some(day) {
            self.current_day = Some(day);
            self.daily_gain_used = 0.0;
            self.daily_company_awarded = false;
            self.rough_event_today = false;
        }
    }

    fn check_guardrails(&self, event: TrustEvent, now: MonoMs) -> Option<TrustBlockReason> {
        let in_cooldown =
            |last: Option<MonoMs>, cd: u64| last.is_some_and(|t| now.0.saturating_sub(t.0) < cd);
        match event {
            TrustEvent::ComfortPurr if self.purr_rewarded_this_session => {
                Some(TrustBlockReason::SessionAlreadyRewarded)
            }
            TrustEvent::PlayInteract(kind)
                if in_cooldown(
                    self.play_last_reward_ms[kind.index()],
                    TRUST_PLAY_COOLDOWN_MS,
                ) =>
            {
                Some(TrustBlockReason::Cooldown)
            }
            TrustEvent::DailyCompany if self.daily_company_awarded => {
                Some(TrustBlockReason::DailyAlreadyAwarded)
            }
            TrustEvent::DailyCompany if self.rough_event_today => {
                Some(TrustBlockReason::RoughEventToday)
            }
            TrustEvent::SensitiveProtest
                if in_cooldown(self.last_protest_ms, TRUST_SENSITIVE_PROTEST_COOLDOWN_MS) =>
            {
                Some(TrustBlockReason::Cooldown)
            }
            TrustEvent::DragShake if self.shake_penalized_this_hold => {
                Some(TrustBlockReason::HoldAlreadyPenalized)
            }
            TrustEvent::OverstimulatedForcePet
                if in_cooldown(self.last_force_pet_ms, TRUST_FORCE_PET_COOLDOWN_MS) =>
            {
                Some(TrustBlockReason::Cooldown)
            }
            _ => None,
        }
    }

    fn record_event_fired(&mut self, event: TrustEvent, now: MonoMs) {
        match event {
            TrustEvent::ComfortPurr => self.purr_rewarded_this_session = true,
            TrustEvent::PlayInteract(kind) => self.play_last_reward_ms[kind.index()] = Some(now),
            TrustEvent::DailyCompany => self.daily_company_awarded = true,
            TrustEvent::SensitiveProtest => {
                self.last_protest_ms = Some(now);
                self.rough_event_today = true;
            }
            TrustEvent::DragShake => {
                self.shake_penalized_this_hold = true;
                self.rough_event_today = true;
            }
            TrustEvent::OverstimulatedForcePet => {
                self.last_force_pet_ms = Some(now);
                self.rough_event_today = true;
            }
            TrustEvent::FeedHungry
            | TrustEvent::DrinkTogether
            | TrustEvent::RespectBoundary
            | TrustEvent::OfflineDecay { .. } => {}
        }
    }

    fn outcome(
        &self,
        reason: &'static str,
        before: f32,
        blocked: Option<TrustBlockReason>,
        daily_cap: f32,
        belly_first_unlocked: bool,
    ) -> TrustDeltaOutcome {
        TrustDeltaOutcome {
            reason,
            before,
            after: self.trust,
            delta: self.trust - before,
            daily_gain_used: self.daily_gain_used,
            daily_cap,
            blocked,
            belly_first_unlocked,
        }
    }
}

fn finite_clamp(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}
