//! 生物共振 Phase 2 全链路引擎接线：长期信任状态、习得玩耍偏好、昼夜作息偏移、边界尊重与日常陪伴追踪。

use crate::{
    stats::{
        bonding::{
            BellyBoundary, HeldWeightMod, PlayTrustKind, TRUST_DAILY_COMPANY_MS,
            TRUST_RESPECT_BOUNDARY_MS, TrustEvent, TrustState,
        },
        circadian::CircadianTracker,
        habits::{PlayHabitKind, PlayHabits},
    },
    time::{LocalDay, LocalTime},
};

use super::*;

/// Phase 2 纯内存运行期追踪状态（绝不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct BioPhase2Runtime {
    /// 最近观测到的本地自然日，供无墙钟事件（如抚摸/拖拽/投喂）结算日封顶。
    pub(super) current_day: Option<LocalDay>,
    /// 最近观测到的本地时刻（自零点起秒数），供主人交互采样昼夜作息。
    pub(super) current_local_time: Option<LocalTime>,
    /// 最近显式注入的原始本地小时（未加昼夜偏移），用于调参修改偏移后即时重算有效小时。
    pub(super) raw_local_hour: Option<u8>,
    /// 进入社交过刺激疲劳态后的边界尊重计时起点；若期间遭强追抚摸则清零取消。
    pub(super) boundary_watch_since: Option<MonoMs>,
    /// 当日累计在线陪伴时长对应的自然日。
    company_day: Option<LocalDay>,
    /// 当日累计在线活跃毫秒数（满 2 小时且无粗暴事件触发 `TrustEvent::DailyCompany`）。
    company_online_ms: u64,
}

impl BioPhase2Runtime {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn note_clock(&mut self, day: LocalDay, time: LocalTime) {
        self.current_day = Some(day);
        self.current_local_time = Some(time);
        if self.company_day != Some(day) {
            self.company_day = Some(day);
            self.company_online_ms = 0;
        }
    }

    pub(super) fn on_overstimulated_entered(&mut self, now: MonoMs) {
        self.boundary_watch_since = Some(now);
    }

    pub(super) fn on_force_pet(&mut self) {
        self.boundary_watch_since = None;
    }

    pub(super) fn take_respect_boundary_due(&mut self, now: MonoMs) -> bool {
        if let Some(since) = self.boundary_watch_since
            && now.0.saturating_sub(since.0) >= TRUST_RESPECT_BOUNDARY_MS
        {
            self.boundary_watch_since = None;
            return true;
        }
        false
    }

    pub(super) fn add_company_ms(&mut self, day: LocalDay, dt_ms: u64) -> bool {
        if self.company_day != Some(day) {
            self.company_day = Some(day);
            self.company_online_ms = 0;
        }
        self.company_online_ms = self.company_online_ms.saturating_add(dt_ms);
        self.company_online_ms >= TRUST_DAILY_COMPANY_MS
    }
}

impl World {
    /// 只读访问长期信任与依恋边界状态机。
    pub fn trust_state(&self) -> &TrustState {
        &self.trust
    }

    /// 只读访问 5 类习得玩耍偏好倍率（所有分量落在 `[0.60, 1.80]`）。
    pub fn play_habits(&self) -> PlayHabits {
        self.play_habits
    }

    /// 只读访问主人作息昼夜偏移跟踪器。
    pub fn circadian_tracker(&self) -> &CircadianTracker {
        &self.circadian
    }

    /// 调试面板或测试覆写长期信任值（自动钳位并同步更新历史峰值）。
    pub fn set_trust(&mut self, value: f32) {
        self.trust.set_value(value);
    }

    /// 调试面板或测试覆写 5 类习得玩耍偏好（自动清洗到 `[0.60, 1.80]`）。
    pub fn set_play_habits(&mut self, habits: PlayHabits) {
        self.play_habits = habits.sanitized();
    }

    /// 调试面板或测试覆写主人作息昼夜偏移小时（自动清洗到 `[-2.5, +2.5]`），若已有本地小时则即时刷新行为昼夜相位。
    pub fn set_circadian_offset(&mut self, offset_hours: f32) {
        self.circadian.set_offset_hours(offset_hours);
        if let Some(raw_hour) = self.bio_phase2.raw_local_hour {
            self.behavior
                .set_local_hour(self.circadian.effective_local_hour(raw_hour));
        }
    }

    /// 按当前信任、情绪与社交电量计算肚皮触碰边界。
    pub(super) fn current_belly_boundary(&self) -> BellyBoundary {
        self.trust.belly_boundary(
            self.affect.anger,
            self.social_battery.overstimulated,
            self.social_battery.level <= 0.20,
            self.petting.rough_stroke(),
        )
    }

    /// 当前被拎起状态下的 `HeldCurl` / `ScruffStruggle` 信任权重倍率。
    pub(super) fn held_weight_mod(&self) -> HeldWeightMod {
        self.trust.held_weight_mod()
    }

    /// 应用一条长期信任事件并在数值变动或首次解锁露肚皮时写入 `target = "bio"` 审计日志。
    pub(super) fn apply_trust_event(&mut self, event: TrustEvent, now: MonoMs) -> Vec<Effect> {
        let day = self.bio_phase2.current_day.unwrap_or(LocalDay(0));
        let outcome = self
            .trust
            .apply_event(event, day, now, self.bio_tuning.growth_pace);
        let mut effects = Vec::new();
        if outcome.changed() {
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: outcome.format_bio_log(),
            });
        }
        if outcome.belly_first_unlocked {
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "event=belly_trust_unlocked trust={:.2} peak={:.2}",
                    outcome.after,
                    self.trust.peak()
                ),
            });
        }
        effects
    }

    /// 记录一次 5 类涌现玩法的主人互动偏好强化并写 `target = "bio"` 审计日志。
    pub(super) fn record_play_habit(&mut self, kind: PlayHabitKind) -> Vec<Effect> {
        let update = self.play_habits.record_engagement(kind);
        vec![Effect::Log {
            level: LogLevel::Info,
            target: "bio".into(),
            message: update.format_bio_log(),
        }]
    }

    /// 采样一次主人活跃作息时刻；若触发跨日 EMA 结算则输出 `target = "bio"` 审计日志。
    pub(super) fn record_circadian_activity(
        &mut self,
        day: LocalDay,
        time: LocalTime,
        weight: f32,
    ) -> Vec<Effect> {
        let Some(update) = self.circadian.record_activity_time(day, time, weight) else {
            return Vec::new();
        };
        if let Some(raw_hour) = self.bio_phase2.raw_local_hour {
            self.behavior
                .set_local_hour(self.circadian.effective_local_hour(raw_hour));
        }
        vec![Effect::Log {
            level: LogLevel::Info,
            target: "bio".into(),
            message: update.format_bio_log(),
        }]
    }

    /// 在主人显式互动时按最近墙钟采样一次作息样本（无墙钟时静默跳过）。
    pub(super) fn sample_circadian_on_interaction(&mut self) -> Vec<Effect> {
        let (Some(day), Some(time)) = (
            self.bio_phase2.current_day,
            self.bio_phase2.current_local_time,
        ) else {
            return Vec::new();
        };
        self.record_circadian_activity(day, time, 1.0)
    }

    /// 推进过刺激边界尊重计时：进入过刺激后满 60 秒未被强追抚摸则奖励 `TrustEvent::RespectBoundary`。
    pub(super) fn tick_respect_boundary(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.bio_phase2.take_respect_boundary_due(now) {
            self.apply_trust_event(TrustEvent::RespectBoundary, now)
        } else {
            Vec::new()
        }
    }

    /// 推进当日在线陪伴计时：满 2 小时且无粗暴事件时每日奖励 1 次 `TrustEvent::DailyCompany`。
    pub(super) fn advance_daily_company(
        &mut self,
        day: LocalDay,
        dt_ms: u64,
        now: MonoMs,
    ) -> Vec<Effect> {
        if dt_ms == 0 {
            return Vec::new();
        }
        if self.bio_phase2.add_company_ms(day, dt_ms) {
            self.apply_trust_event(TrustEvent::DailyCompany, now)
        } else {
            Vec::new()
        }
    }

    /// 注入经 `CircadianTracker` 偏移后的有效本地小时（`hour >= 24` 仍保留原越界清空回退语义）。
    pub(super) fn apply_local_hour_with_circadian(&mut self, hour: u8) {
        if hour < 24 {
            self.bio_phase2.raw_local_hour = Some(hour);
            let effective = self.circadian.effective_local_hour(hour);
            self.behavior.set_local_hour(effective);
        } else {
            self.bio_phase2.raw_local_hour = None;
            self.behavior.set_local_hour(hour);
        }
    }

    /// 触发指定陪玩通道的信任事件并同步采样作息。
    pub(super) fn record_play_trust_and_habit(
        &mut self,
        trust_kind: Option<PlayTrustKind>,
        habit_kind: Option<PlayHabitKind>,
        now: MonoMs,
    ) -> Vec<Effect> {
        let mut effects = self.sample_circadian_on_interaction();
        if let Some(kind) = trust_kind {
            effects.extend(self.apply_trust_event(TrustEvent::PlayInteract(kind), now));
        }
        if let Some(habit) = habit_kind {
            effects.extend(self.record_play_habit(habit));
        }
        effects
    }
}
