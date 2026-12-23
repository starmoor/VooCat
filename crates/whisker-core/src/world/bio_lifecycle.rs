//! 四档连续平滑离线追赶、在线自主生活兜底与无头生物仿真单步入口。

use super::*;

/// Tier 1 短离上限（1 小时）。
pub const CATCH_UP_TIER1_MAX_MS: u64 = 3_600_000;
/// Tier 2 过夜/半日上限（12 小时）。
pub const CATCH_UP_TIER2_MAX_MS: u64 = 12 * 3_600_000;
/// Tier 3 周末短假上限（72 小时）。
pub const CATCH_UP_TIER3_MAX_MS: u64 = 72 * 3_600_000;
/// Tier 4 长假追赶封顶时长（366 天）。
pub const CATCH_UP_MAX_MS: u64 = 366 * 86_400_000;
/// 深度睡眠腺苷清除补算封顶（8 小时）。
const DEEP_SLEEP_CAP_MS: u64 = 8 * 3_600_000;
/// 离线追赶体脂与肌肉最大允许漂移（±3.0）。
pub const CATCH_UP_MAX_BODY_DRIFT: f32 = 3.0;

/// 在线自主喝水口渴阈值与距上次主人互动的最小间隔（20 分钟）。
pub const AUTO_DRINK_THIRST_THRESHOLD: f32 = 78.0;
pub const AUTO_DRINK_IDLE_MS: u64 = 20 * 60_000;
pub const AUTO_DRINK_THIRST_DELTA: f32 = -40.0;
pub const AUTO_DRINK_HEALTH_DELTA: f32 = 1.5;

/// 在线自主觅食饥饿阈值与距上次主人投喂的最小间隔（45 分钟）。
pub const AUTO_EAT_HUNGER_THRESHOLD: f32 = 82.0;
pub const AUTO_EAT_IDLE_MS: u64 = 45 * 60_000;
pub const AUTO_EAT_HUNGER_DELTA: f32 = -35.0;

/// 离线追赶四档分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatchUpTier {
    /// `<= 1h`：短离，按小步平滑推进。
    Short,
    /// `1h < Δt <= 12h`：过夜/半日，沿用深度睡眠封顶 8h 腺苷清除与睡眠低速率饥渴。
    Overnight,
    /// `12h < Δt <= 72h`：周末短假，前 8h 睡眠 + 8–72h 自主维持态。
    Weekend,
    /// `> 72h`（封顶 366d）：长假安全思念稳态，体脂与肌肉漂移钳制在 `±3.0` 内。
    LongVacation,
}

impl CatchUpTier {
    pub fn classify(elapsed_ms: u64) -> Self {
        if elapsed_ms <= CATCH_UP_TIER1_MAX_MS {
            Self::Short
        } else if elapsed_ms <= CATCH_UP_TIER2_MAX_MS {
            Self::Overnight
        } else if elapsed_ms <= CATCH_UP_TIER3_MAX_MS {
            Self::Weekend
        } else {
            Self::LongVacation
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Overnight => "overnight",
            Self::Weekend => "weekend",
            Self::LongVacation => "long_vacation",
        }
    }
}

/// 在线自主生活兜底的单调时钟与统计状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct SelfCareState {
    first_seen: Option<MonoMs>,
    last_owner_interact: Option<MonoMs>,
    last_owner_feed: Option<MonoMs>,
    last_auto_drink: Option<MonoMs>,
    last_auto_eat: Option<MonoMs>,
    auto_drink_count: u32,
    auto_eat_count: u32,
}

impl SelfCareState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn note_seen(&mut self, now: MonoMs) {
        if self.first_seen.is_none() {
            self.first_seen = Some(now);
        }
    }

    pub(super) fn note_owner_interaction(&mut self, now: MonoMs) {
        self.note_seen(now);
        self.last_owner_interact = Some(now);
    }

    pub(super) fn note_owner_feed(&mut self, now: MonoMs) {
        self.note_owner_interaction(now);
        self.last_owner_feed = Some(now);
    }

    fn since_owner_interaction(&self, now: MonoMs) -> u64 {
        let base = self.last_owner_interact.or(self.first_seen).unwrap_or(now);
        now.0.saturating_sub(base.0)
    }

    fn since_owner_feed(&self, now: MonoMs) -> u64 {
        let base = self.last_owner_feed.or(self.first_seen).unwrap_or(now);
        now.0.saturating_sub(base.0)
    }
}

impl World {
    /// 返回在线自主喝水与自主觅食的累计触发次数 `(auto_drink, auto_eat)`。
    pub fn self_care_counts(&self) -> (u32, u32) {
        (
            self.self_care.auto_drink_count,
            self.self_care.auto_eat_count,
        )
    }

    /// 记录主人主动互动时刻（用于在线自主喝水/觅食的空闲窗口判定）。
    pub(super) fn note_owner_interaction(&mut self, now: MonoMs, is_feed: bool) {
        if is_feed {
            self.self_care.note_owner_feed(now);
        } else {
            self.self_care.note_owner_interaction(now);
        }
    }

    /// 执行 4 档连续平滑离线追赶，并输出 `target = "bio"` 审计日志。
    pub(super) fn handle_catch_up(&mut self, elapsed_ms: u64) -> Vec<Effect> {
        let capped_ms = elapsed_ms.min(CATCH_UP_MAX_MS);
        let tier = CatchUpTier::classify(capped_ms);
        let before = self.stats.needs();

        let slept_for_mind = match tier {
            CatchUpTier::Short => {
                // Tier 1（<= 1h）：按小步推进腺苷与消化代谢，保留既有小憩语义。
                self.behavior.catch_up_adenosine(&mut self.stats, capped_ms);
                let digest = self
                    .stomach
                    .digest(BodyState::Sleeping, capped_ms, &self.bio_tuning);
                let profile = self.cat_profile_light();
                let outcome = self.metabolic.step_activity(
                    crate::stats::MetabolicActivityInput {
                        profile: &profile,
                        body_fat: before.weight,
                        muscle: before.muscle,
                        activity: crate::stats::ActivityLevel::Resting,
                        drained_kcal: digest.drained_kcal,
                        steps_delta: 0,
                        extra_active_kcal: 0.0,
                        dt_ms: capped_ms,
                    },
                    &self.bio_tuning,
                );
                let mut n = self.stats.needs();
                n.hunger = (n.hunger + digest.hunger_delta).clamp(0.0, 100.0);
                n.weight = clamp_body_drift(before.weight, before.weight + outcome.body_fat_delta);
                n.muscle = clamp_body_drift(before.muscle, before.muscle + outcome.muscle_delta);
                n.health = (n.health + outcome.health_delta).clamp(0.0, 100.0);
                self.stats.restore_needs(n);
                let _ =
                    self.social_battery
                        .recover(BodyState::Sleeping, capped_ms, &self.bio_tuning);
                capped_ms
            }
            CatchUpTier::Overnight => {
                // Tier 2（1h..=12h）：前 8h 深度睡眠腺苷清除；胃内余粮整夜排空并走静息 BMR 代谢结算。
                let deep_ms = capped_ms.min(DEEP_SLEEP_CAP_MS);
                self.behavior.catch_up_adenosine(&mut self.stats, deep_ms);
                let digest = self.stomach.flush_all(&self.bio_tuning);
                let profile = self.cat_profile_light();
                let outcome = self.metabolic.step_activity(
                    crate::stats::MetabolicActivityInput {
                        profile: &profile,
                        body_fat: before.weight,
                        muscle: before.muscle,
                        activity: crate::stats::ActivityLevel::Resting,
                        drained_kcal: digest.drained_kcal,
                        steps_delta: 0,
                        extra_active_kcal: 0.0,
                        dt_ms: capped_ms,
                    },
                    &self.bio_tuning,
                );
                let mut n = self.stats.needs();
                if capped_ms > DEEP_SLEEP_CAP_MS {
                    let extra_h = (capped_ms - DEEP_SLEEP_CAP_MS) as f32 / 3_600_000.0;
                    n.hunger = (n.hunger + 2.5 * extra_h).min(68.0);
                    n.thirst = (n.thirst + 3.5 * extra_h).min(64.0);
                }
                n.hunger = (n.hunger + digest.hunger_delta).clamp(0.0, 100.0);
                n.weight = clamp_body_drift(before.weight, before.weight + outcome.body_fat_delta);
                n.muscle = clamp_body_drift(before.muscle, before.muscle + outcome.muscle_delta);
                n.health = (n.health + outcome.health_delta).clamp(0.0, 100.0);
                self.stats.restore_needs(n);
                self.social_battery.restore_full();
                deep_ms
            }
            CatchUpTier::Weekend => {
                // Tier 3（12h..=72h）：前 8h 深度睡眠；8..=72h 进入自主维持态（低耗平衡，防饥渴跌健康）。
                self.behavior
                    .catch_up_adenosine(&mut self.stats, DEEP_SLEEP_CAP_MS);
                let _ = self.stomach.flush_all(&self.bio_tuning);
                self.metabolic.energy_balance = 0.0;
                self.metabolic.reset_rolling_window();
                self.social_battery.restore_full();
                let extra_days = (capped_ms - DEEP_SLEEP_CAP_MS) as f32 / 86_400_000.0;
                let mut n = self.stats.needs();
                n.hunger = n.hunger.min(62.0);
                n.thirst = n.thirst.min(58.0);
                n.fatigue = n.fatigue.min(30.0);
                n.health = n.health.max(75.0);
                // 自主维持态按微弱低耗平衡（约 -5 kcal/天），轻微向自然基线收拢。
                n.weight = clamp_body_drift(before.weight, before.weight - 0.2 * extra_days);
                let mus_target =
                    before.muscle + (35.0 - before.muscle) * (0.04 * extra_days).min(0.15);
                n.muscle = clamp_body_drift(before.muscle, mus_target);
                self.stats.restore_needs(n);
                DEEP_SLEEP_CAP_MS
            }
            CatchUpTier::LongVacation => {
                // Tier 4（> 72h，封顶 366d）：前 72h 过渡至安全思念稳态，体脂与肌肉漂移钳制在 ±3.0 内。
                self.behavior
                    .catch_up_adenosine(&mut self.stats, DEEP_SLEEP_CAP_MS);
                let _ = self.stomach.flush_all(&self.bio_tuning);
                self.metabolic.energy_balance = 0.0;
                self.metabolic.reset_rolling_window();
                self.social_battery.restore_full();
                let extra_days = (capped_ms - CATCH_UP_TIER3_MAX_MS) as f32 / 86_400_000.0;
                let blend = (extra_days / 30.0).min(1.0) * 0.25;
                let mut n = self.stats.needs();
                n.hunger = 58.0;
                n.thirst = 52.0;
                n.fatigue = 25.0;
                n.health = n.health.max(75.0);
                n.happiness = n.happiness.clamp(45.0, 75.0);
                let weight_target = before.weight + (30.0 - before.weight) * blend;
                let muscle_target = before.muscle + (35.0 - before.muscle) * blend;
                n.weight = clamp_body_drift(before.weight, weight_target);
                n.muscle = clamp_body_drift(before.muscle, muscle_target);
                self.stats.restore_needs(n);
                DEEP_SLEEP_CAP_MS
            }
        };

        // 兜底体脂与肌肉漂移钳制（±3.0），并正常推进年龄（上限 360 月）。
        let mut after = self.stats.needs();
        after.weight = clamp_body_drift(before.weight, after.weight);
        after.muscle = clamp_body_drift(before.muscle, after.muscle);
        self.stats.restore_needs(after);

        self.age_months = crate::stats::advance_age(self.age_months, capped_ms);
        self.tick_affect_modulated(capped_ms);
        self.mind.back_from_sleep(slept_for_mind);

        let final_n = self.stats.needs();
        let mut effects = vec![Effect::Log {
            level: LogLevel::Info,
            target: "bio".into(),
            message: format!(
                "offline_catchup tier={} elapsed_ms={} capped_ms={} hunger={:.1} thirst={:.1} fatigue={:.1} weight={:.2} muscle={:.2} health={:.1} age_months={:.2}",
                tier.as_str(),
                elapsed_ms,
                capped_ms,
                final_n.hunger,
                final_n.thirst,
                final_n.fatigue,
                final_n.weight,
                final_n.muscle,
                final_n.health,
                self.age_months,
            ),
        }];
        let elapsed_hours = capped_ms as f32 / 3_600_000.0;
        if elapsed_hours > crate::stats::bonding::TRUST_OFFLINE_GRACE_HOURS {
            let mono = self.last_mono.unwrap_or(self.last_tick);
            effects.extend(self.apply_trust_event(
                crate::stats::bonding::TrustEvent::OfflineDecay { elapsed_hours },
                mono,
            ));
        }
        effects
    }

    /// 在线「自主生活兜底」门控检查：命中静默/物理/开箱/密码框/拖拽/退场时暂缓。
    fn self_care_blocked(&self) -> bool {
        self.onboard.is_some()
            || self.depart.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.perception.is_quiet()
            || self.behavior.is_physical()
            || self.behavior.is_held()
            || self.pomodoro.is_quiet_focus()
    }

    /// 检查并执行在线自主喝水与自主觅食兜底（不加 `Joy`、不加 `trust`，写 `target = "bio"` 审计日志）。
    pub(super) fn maybe_self_care(&mut self, now: MonoMs) -> Vec<Effect> {
        self.self_care.note_seen(now);
        if self.self_care_blocked() {
            return Vec::new();
        }
        let mut effects = Vec::new();
        let mut needs = self.stats.needs();
        let mut changed = false;

        // 1. 自主喝水：thirst >= 78.0 且距上次主人主动互动 >= 20 分钟。
        let drink_ready = needs.thirst >= AUTO_DRINK_THIRST_THRESHOLD
            && self.self_care.since_owner_interaction(now) >= AUTO_DRINK_IDLE_MS
            && self
                .self_care
                .last_auto_drink
                .is_none_or(|prev| now.0.saturating_sub(prev.0) >= AUTO_DRINK_IDLE_MS);
        if drink_ready {
            let before_thirst = needs.thirst;
            needs.thirst = (needs.thirst + AUTO_DRINK_THIRST_DELTA).clamp(0.0, 100.0);
            needs.health = (needs.health + AUTO_DRINK_HEALTH_DELTA).clamp(0.0, 100.0);
            self.stomach.stomach_fullness = (self.stomach.stomach_fullness + 0.08).clamp(0.0, 1.0);
            changed = true;
            self.self_care.last_auto_drink = Some(now);
            self.self_care.auto_drink_count = self.self_care.auto_drink_count.saturating_add(1);
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "self_care kind=auto_drink thirst_before={before_thirst:.1} thirst_after={:.1} health={:.1}",
                    needs.thirst, needs.health
                ),
            });
        }

        // 2. 自主觅食：hunger >= 82.0 且距上次主人投喂 >= 45 分钟，接通胃充盈与能量结余池钩子。
        let eat_ready = needs.hunger >= AUTO_EAT_HUNGER_THRESHOLD
            && self.self_care.since_owner_feed(now) >= AUTO_EAT_IDLE_MS
            && self
                .self_care
                .last_auto_eat
                .is_none_or(|prev| now.0.saturating_sub(prev.0) >= AUTO_EAT_IDLE_MS);
        if eat_ready {
            let before_hunger = needs.hunger;
            needs.hunger = (needs.hunger + AUTO_EAT_HUNGER_DELTA).clamp(0.0, 100.0);
            needs.health = (needs.health + 1.8).clamp(0.0, 100.0);
            // 常规自主觅食补入 +0.25 胃充盈与 +85 kcal 维持量；落入偏瘦安全线（< 24）时清零负赤字，防止 90 天零互动跌破低脂保护线。
            if needs.weight < 24.0 && self.metabolic.energy_balance < 0.0 {
                self.metabolic.energy_balance = 0.0;
            }
            self.stomach.stomach_fullness = (self.stomach.stomach_fullness + 0.25).clamp(0.0, 1.0);
            self.metabolic.add_energy_kcal(85.0, &self.bio_tuning);
            changed = true;
            self.self_care.last_auto_eat = Some(now);
            self.self_care.auto_eat_count = self.self_care.auto_eat_count.saturating_add(1);
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "self_care kind=auto_eat hunger_before={before_hunger:.1} hunger_after={:.1} fullness={:.2} energy_balance={:.1} health={:.1}",
                    needs.hunger, self.stomach.stomach_fullness, self.metabolic.energy_balance, needs.health
                ),
            });
        }

        if changed {
            self.stats.restore_needs(needs);
        }
        effects
    }

    /// 无头确定性生物步进入口（供 `bio_sim` 等长时间仿真以 `dt = 60s` 高速推进，不截断 5s 观察上限）。
    pub fn advance_bio_step(
        &mut self,
        now: UnixMs,
        mono: MonoMs,
        dt_ms: u64,
        offset_secs: i32,
    ) -> Vec<Effect> {
        self.last_now = Some(now);
        self.bump_mono(mono);
        self.cover.tick(mono);
        let (obs_day, local) = local_parts(now, offset_secs);
        self.bio_phase2.note_clock(obs_day, local);
        self.apply_local_hour_with_circadian((local.0 / 3600) as u8);
        self.sync_pedometer_day(obs_day);
        self.sync_water_bowl_day(obs_day);
        if self.last_observe.is_none_or(|prev| mono >= prev) {
            self.last_observe = Some(mono);
        }
        if self.onboard.is_some() || self.depart.is_some() {
            return Vec::new();
        }
        let (body, activity) = if self.behavior.current == Behavior::Sleep {
            (BodyState::Sleeping, crate::stats::ActivityLevel::Resting)
        } else {
            (BodyState::Awake, crate::stats::ActivityLevel::Calm)
        };
        self.step_bio_metabolism_with_activity(body, activity, dt_ms);
        self.age_months = crate::stats::advance_age(self.age_months, dt_ms);
        self.tick_affect_modulated(dt_ms);
        let (_, mut effects) = self.recover_social_battery(body, dt_ms);
        if self.perception.presence == crate::perceive::Presence::Active && dt_ms > 0 {
            effects.extend(self.record_circadian_activity(obs_day, local, dt_ms as f32 / 60_000.0));
            effects.extend(self.advance_daily_company(obs_day, dt_ms, mono));
        }
        effects.extend(self.tick_respect_boundary(mono));
        effects.extend(self.maybe_self_care(mono));
        effects
    }
}

fn clamp_body_drift(before: f32, target: f32) -> f32 {
    let lo = (before - CATCH_UP_MAX_BODY_DRIFT).max(0.0);
    let hi = (before + CATCH_UP_MAX_BODY_DRIFT).min(100.0);
    target.clamp(lo, hi)
}
