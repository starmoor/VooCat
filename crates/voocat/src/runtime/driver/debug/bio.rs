//! 运行时生理调试内存态管理：维护仅内存 `BioTuning` 覆盖、`BioAuditRing` 日志采集、快照组装与动作执行。

use std::io;

use whisker_core::{
    event::Event,
    logging::LogLevel,
    stats::{BioTuning as CoreBioTuning, CapabilityView, CatProfile, SocialBattery, bmr_per_hour},
    time::{MonoMs, UnixMs},
    world::DebugPatch,
};
use whisker_platform::bio_debug::{
    BELLY_UNLOCK_TRUST, BIO_LOG_TARGET, BioAuditEntry, BioAuditEvent, BioAuditField, BioAuditRing,
    BioDebugAction, BioDebugSnapshot, BioLogLevel, BioStateWrite, BioTelemetrySnapshot,
    BioTimeStep, BioTuning, ENERGY_BALANCE_RANGE, OWNER_PEAK_OFFSET_RANGE, PlayHabitsSnapshot,
};

use super::App;

const OVERSTIMULATED_BATTERY_THRESHOLD: f32 = 0.15;
const BELLY_UNLOCK_MAX_ANGER: f32 = 0.2;
const ONLINE_STEP_CHUNK_MS: u64 = 60_000;

/// 仅驻留内存的生理共振调试状态（严禁序列化写入 `profile.json` 或 `settings.toml`）。
#[derive(Debug, Clone)]
pub(in crate::runtime) struct BioDebugRuntime {
    tuning: BioTuning,
    stomach_fullness: f32,
    treat_satiation: f32,
    energy_balance: f32,
    daily_active_kcal: f32,
    social_battery: f32,
    trust: f32,
    habits: PlayHabitsSnapshot,
    owner_peak_hour_offset: f32,
    audit_ring: BioAuditRing,
}

impl Default for BioDebugRuntime {
    fn default() -> Self {
        let state = BioStateWrite::default();
        Self {
            tuning: BioTuning::default(),
            stomach_fullness: state.stomach_fullness,
            treat_satiation: state.treat_satiation,
            energy_balance: state.energy_balance,
            daily_active_kcal: 0.0,
            social_battery: state.social_battery,
            trust: state.trust,
            habits: PlayHabitsSnapshot::default(),
            owner_peak_hour_offset: 0.0,
            audit_ring: BioAuditRing::default(),
        }
    }
}

impl BioDebugRuntime {
    /// 返回当前仅内存 `BioTuning` 覆盖值。
    pub(in crate::runtime) fn tuning(&self) -> BioTuning {
        self.tuning
    }

    /// 返回有界 `target = "bio"` 审计环形缓冲只读引用。
    pub(in crate::runtime) fn audit_ring(&self) -> &BioAuditRing {
        &self.audit_ring
    }

    /// 写入一条结构化 `target = "bio"` 审计日志（超出上限自动淘汰最旧记录）。
    pub(in crate::runtime) fn push_audit(&mut self, entry: BioAuditEntry) {
        self.audit_ring.push(entry);
    }

    /// 采集内核通过 `Effect::Log { target: "bio", .. }` 发射的原始审计行。
    pub(in crate::runtime) fn ingest_raw_log(&mut self, level: LogLevel, message: &str) {
        if let Some(entry) = parse_raw_bio_log(level, message) {
            self.audit_ring.push(entry);
        }
    }
}

impl App {
    /// 组装 Phase 2 T6 四分区生理调试快照（含只读遥测与计算型指南）。
    pub(in crate::runtime) fn build_bio_debug_snapshot(&self) -> BioDebugSnapshot {
        let needs = self.world.needs();
        let personality = self.world.personality();
        let affect = self.world.affect();
        let age_months = self.world.age_months();
        let breed = self.world.breed();
        let tuning = self.bio_debug.tuning.sanitized();

        let state = BioStateWrite {
            body_fat: needs.weight,
            muscle: needs.muscle,
            stomach_fullness: self.bio_debug.stomach_fullness,
            treat_satiation: self.bio_debug.treat_satiation,
            energy_balance: self.bio_debug.energy_balance,
            social_battery: self.bio_debug.social_battery,
            trust: self.bio_debug.trust,
            affect: [affect.joy, affect.fear, affect.anger],
        }
        .sanitized();

        let profile = CatProfile {
            breed,
            age_months,
            personality,
            ..CatProfile::default()
        };
        let core_tuning = CoreBioTuning::from_growth_pace(tuning.growth_pace);
        let bmr = bmr_per_hour(&profile, state.muscle, &core_tuning);
        let overstimulated = state.social_battery <= OVERSTIMULATED_BATTERY_THRESHOLD;
        let social = SocialBattery::new(state.social_battery, overstimulated, &core_tuning);
        let cap = CapabilityView::derive(
            &needs,
            &profile,
            affect,
            social,
            self.world.weather_kind(),
            state.trust,
        );
        let belly_unlocked = state.trust >= BELLY_UNLOCK_TRUST
            && affect.anger < BELLY_UNLOCK_MAX_ANGER
            && !overstimulated;

        let telemetry = BioTelemetrySnapshot {
            bmr_per_hour: bmr,
            energy_balance: state.energy_balance,
            daily_active_kcal: clamp_finite(self.bio_debug.daily_active_kcal, 0.0, 2000.0, 0.0),
            effective_softness: cap.effective_softness,
            effective_dependency: cap.effective_dependency,
            effective_lively: cap.effective_lively,
            habits: self.bio_debug.habits.sanitized(),
            owner_peak_hour_offset: clamp_finite(
                self.bio_debug.owner_peak_hour_offset,
                OWNER_PEAK_OFFSET_RANGE.0,
                OWNER_PEAK_OFFSET_RANGE.1,
                0.0,
            ),
            overstimulated,
            belly_unlocked,
            recent_bio_logs: self.bio_debug.audit_ring.snapshot(),
        };

        BioDebugSnapshot::build(state, tuning, telemetry)
    }

    /// 发射一条 `target = "bio"` 结构化审计日志，同时写入日志文件、调试日志与最近 10 条环形缓冲。
    pub(in crate::runtime) fn emit_bio_audit(&mut self, entry: BioAuditEntry) {
        let level = match entry.level {
            BioLogLevel::Info => LogLevel::Info,
            BioLogLevel::Debug => LogLevel::Debug,
        };
        let line = entry.format_line();
        self.logger.log(level, BIO_LOG_TARGET, &line);
        self.push_debug_log(BIO_LOG_TARGET, &line);
        self.bio_debug.push_audit(entry);
    }

    /// 执行 T6 调试面板动作：状态直写、仅内存 `BioTuning` 覆盖/重置、以及时间快进。
    pub(in crate::runtime) fn handle_bio_debug_action(
        &mut self,
        action: BioDebugAction,
        now: MonoMs,
    ) -> io::Result<String> {
        let msg = match action {
            BioDebugAction::ApplyState(raw) => self.apply_bio_state_write(raw)?,
            BioDebugAction::ApplyTuning(raw) => self.apply_bio_tuning_override(raw, "manual_set"),
            BioDebugAction::SetGrowthPacePreset(preset) => {
                let mut next = self.bio_debug.tuning;
                next.apply_pace_preset(preset);
                self.apply_bio_tuning_override(next, preset.key())
            }
            BioDebugAction::ResetTuning => self.reset_bio_tuning_override("reset_button"),
            BioDebugAction::FastForward(step) => self.apply_bio_fast_forward(step, now)?,
        };
        self.set_debug_feedback_tagged(BIO_LOG_TARGET, msg.clone());
        Ok(msg)
    }

    fn apply_bio_state_write(&mut self, raw: BioStateWrite) -> io::Result<String> {
        let before_fat = self.world.needs().weight;
        let before_trust = self.bio_debug.trust;
        let clean = raw.sanitized();

        let mut needs = self.world.needs();
        needs.weight = clean.body_fat;
        needs.muscle = clean.muscle;
        let patch = DebugPatch {
            needs,
            personality: self.world.personality(),
            age_months: self.world.age_months(),
            pos: None,
            overrides: self.world.debug_overrides(),
        };
        let effects = self.world.apply_debug_patch(patch);
        for effect in effects {
            self.execute(effect)?;
        }
        self.world
            .debug_set_affect(clean.affect[0], clean.affect[1], clean.affect[2]);

        self.bio_debug.stomach_fullness = clean.stomach_fullness;
        self.bio_debug.treat_satiation = clean.treat_satiation;
        self.bio_debug.energy_balance = clamp_finite(
            clean.energy_balance,
            ENERGY_BALANCE_RANGE.0,
            ENERGY_BALANCE_RANGE.1,
            0.0,
        );
        self.bio_debug.social_battery = clean.social_battery;
        self.bio_debug.trust = clean.trust;

        let entry = BioAuditEntry::new(BioAuditEvent::DebugStateWrite, "manual_write")
            .with_field(BioAuditField::delta(
                "body_fat",
                before_fat,
                clean.body_fat,
                1,
            ))
            .with_field(BioAuditField::float("muscle", clean.muscle, 1))
            .with_field(BioAuditField::delta("trust", before_trust, clean.trust, 1))
            .with_field(BioAuditField::float(
                "social_battery",
                clean.social_battery,
                2,
            ))
            .with_field(BioAuditField::float(
                "energy_balance",
                clean.energy_balance,
                1,
            ))
            .with_field(BioAuditField::bool("persisted", false));
        self.emit_bio_audit(entry);
        Ok(format!(
            "已写入生理状态（体脂 {:.1} / 肌肉 {:.1} / 信任 {:.1}，仅内存生效）",
            clean.body_fat, clean.muscle, clean.trust
        ))
    }

    fn apply_bio_tuning_override(&mut self, raw: BioTuning, reason: &str) -> String {
        let prev = self.bio_debug.tuning;
        let next = raw.sanitized();
        self.bio_debug.tuning = next;
        if let Some(entry) = prev.build_override_audit(&next, reason) {
            self.emit_bio_audit(entry);
            format!(
                "已临时覆盖 BioTuning（成长倍率 {:.1}×，仅内存生效，未落盘）",
                next.growth_pace
            )
        } else {
            "BioTuning 参数未发生变化".to_string()
        }
    }

    fn reset_bio_tuning_override(&mut self, reason: &str) -> String {
        let prev = self.bio_debug.tuning;
        self.bio_debug.tuning.reset_to_default();
        if let Some(entry) = prev.build_reset_audit(reason) {
            self.emit_bio_audit(entry);
            "已恢复全部 BioTuning 默认值（未落盘）".to_string()
        } else {
            "BioTuning 已是默认值".to_string()
        }
    }

    fn apply_bio_fast_forward(&mut self, step: BioTimeStep, now: MonoMs) -> io::Result<String> {
        let before_fat = self.world.needs().weight;
        let before_hunger = self.world.needs().hunger;
        if step.uses_offline_catchup() {
            let elapsed_ms = step.seconds().saturating_mul(1_000);
            self.feed(vec![Event::CatchUp { elapsed_ms }])?;
        } else {
            let total_ms = step.seconds().saturating_mul(1_000);
            let mut remaining = total_ms;
            let mut sim_unix = self.clock.unix();
            let mut sim_mono = now;
            let offset = self.platform.local_offset_secs(sim_unix);
            while remaining > 0 {
                let dt = remaining.min(ONLINE_STEP_CHUNK_MS);
                sim_unix = UnixMs(sim_unix.0.saturating_add(dt));
                sim_mono = MonoMs(sim_mono.0.saturating_add(dt));
                let effects = self.world.advance_bio_step(sim_unix, sim_mono, dt, offset);
                for effect in effects {
                    self.execute(effect)?;
                }
                remaining = remaining.saturating_sub(dt);
            }
        }
        let after = self.world.needs();
        let entry = BioAuditEntry::new(BioAuditEvent::DebugFastForward, step.key())
            .with_field(BioAuditField::float("hours", step.hours(), 1))
            .with_field(BioAuditField::bool("offline", step.uses_offline_catchup()))
            .with_field(BioAuditField::delta(
                "body_fat",
                before_fat,
                after.weight,
                2,
            ))
            .with_field(BioAuditField::delta(
                "hunger",
                before_hunger,
                after.hunger,
                1,
            ))
            .with_field(BioAuditField::bool("persisted", false));
        self.emit_bio_audit(entry);
        Ok(format!(
            "已推进时间 {}（饥饿 {:.1}->{:.1}，体脂 {:.1}->{:.1}）",
            step.label(),
            before_hunger,
            after.hunger,
            before_fat,
            after.weight
        ))
    }
}

fn parse_raw_bio_log(level: LogLevel, message: &str) -> Option<BioAuditEntry> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let first = *tokens.first()?;

    let (event, default_reason, start_idx) = if let Some(ev_name) = first.strip_prefix("event=") {
        let ev = parse_bio_event(ev_name).unwrap_or_else(|| fallback_event(level));
        (ev, "core_event", 1)
    } else if first == "offline_catchup" {
        (BioAuditEvent::OfflineCatchup, "offline_catchup", 1)
    } else if first == "self_care" {
        let ev = if tokens.contains(&"kind=auto_drink") {
            BioAuditEvent::AutoDrink
        } else if tokens.contains(&"kind=auto_eat") {
            BioAuditEvent::AutoEat
        } else {
            fallback_event(level)
        };
        (ev, "self_care", 1)
    } else {
        (fallback_event(level), "bio_log", 0)
    };

    let mut reason = default_reason.to_string();
    let mut fields = Vec::new();
    for tok in &tokens[start_idx..] {
        if let Some((k, v)) = tok.split_once('=') {
            if k == "reason" {
                reason = v.to_string();
            } else if k == "tier" && first == "offline_catchup" {
                reason = v.to_string();
                fields.push(BioAuditField::text(k, v));
            } else if k != "kind" || first != "self_care" {
                fields.push(BioAuditField::text(k, v));
            }
        } else {
            fields.push(BioAuditField::text("raw", *tok));
        }
    }

    let mut entry = BioAuditEntry::new(event, reason);
    entry.level = match level {
        LogLevel::Debug => BioLogLevel::Debug,
        _ => BioLogLevel::Info,
    };
    entry.fields = fields;
    Some(entry)
}

fn parse_bio_event(raw: &str) -> Option<BioAuditEvent> {
    match raw {
        "feed_eaten" => Some(BioAuditEvent::FeedEaten),
        "feed_partial" => Some(BioAuditEvent::FeedPartial),
        "feed_refused_full" => Some(BioAuditEvent::FeedRefusedFull),
        "feed_refused_satiated" => Some(BioAuditEvent::FeedRefusedSatiated),
        "trust_delta" => Some(BioAuditEvent::TrustDelta),
        "overstimulated_enter" => Some(BioAuditEvent::OverstimulatedEnter),
        "overstimulated_exit" => Some(BioAuditEvent::OverstimulatedExit),
        "belly_trust_unlocked" => Some(BioAuditEvent::BellyTrustUnlocked),
        "body_condition_changed" => Some(BioAuditEvent::BodyConditionChanged),
        "mood_tone_changed" => Some(BioAuditEvent::MoodToneChanged),
        "auto_drink" => Some(BioAuditEvent::AutoDrink),
        "auto_eat" => Some(BioAuditEvent::AutoEat),
        "offline_catchup" => Some(BioAuditEvent::OfflineCatchup),
        "habit_update" => Some(BioAuditEvent::HabitUpdate),
        "metabolic_digest" => Some(BioAuditEvent::MetabolicDigest),
        "affect_impulse" => Some(BioAuditEvent::AffectImpulse),
        "debug_tuning_override" => Some(BioAuditEvent::DebugTuningOverride),
        "debug_tuning_reset" => Some(BioAuditEvent::DebugTuningReset),
        "debug_state_write" => Some(BioAuditEvent::DebugStateWrite),
        "debug_fast_forward" => Some(BioAuditEvent::DebugFastForward),
        _ => None,
    }
}

fn fallback_event(level: LogLevel) -> BioAuditEvent {
    match level {
        LogLevel::Debug => BioAuditEvent::MetabolicDigest,
        _ => BioAuditEvent::BodyConditionChanged,
    }
}

fn clamp_finite(value: f32, min: f32, max: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}
