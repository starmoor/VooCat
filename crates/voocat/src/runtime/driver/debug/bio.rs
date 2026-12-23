//! 运行时生理调试内存态管理：直连真实 `World` 生理状态、`BioTuning` 覆盖、`BioAuditRing` 日志采集与动作执行。

use std::io;

use whisker_core::{
    event::Event,
    logging::LogLevel,
    stats::{BioTuning as CoreBioTuning, bmr_per_hour},
    time::{MonoMs, UnixMs},
    world::DebugPatch,
};
use whisker_platform::bio_debug::{
    BIO_LOG_TARGET, BioAuditEntry, BioAuditEvent, BioAuditField, BioAuditRing, BioDebugAction,
    BioDebugSnapshot, BioLogLevel, BioStateWrite, BioTelemetrySnapshot, BioTimeStep, BioTuning,
    OWNER_PEAK_OFFSET_RANGE, PlayHabitsSnapshot,
};

use super::App;

const ONLINE_STEP_CHUNK_MS: u64 = 60_000;

/// 仅驻留内存的生理共振调试运行态（不保留影子状态字段，只维护有界 `target = "bio"` 审计环形缓冲）。
#[derive(Debug, Clone, Default)]
pub(in crate::runtime) struct BioDebugRuntime {
    audit_ring: BioAuditRing,
}

impl BioDebugRuntime {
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
    /// 读取当前真实 `World` 中的仅内存 `BioTuning` 覆盖值并投影为平台契约结构。
    pub(in crate::runtime) fn bio_debug_tuning(&self) -> BioTuning {
        from_core_tuning(self.world.bio_tuning())
    }

    /// 组装 Phase 2 T6 四分区生理调试快照（全部指标直读真实 `World`，含只读遥测与计算型指南）。
    pub(in crate::runtime) fn build_bio_debug_snapshot(&self) -> BioDebugSnapshot {
        let needs = self.world.needs();
        let affect = self.world.affect();
        let stomach = self.world.stomach();
        let metabolic = self.world.metabolic_tracker();
        let social = self.world.social_battery();
        let trust = self.world.trust_state();
        let habits = self.world.play_habits();
        let core_tuning = self.world.bio_tuning();
        let tuning = from_core_tuning(core_tuning);

        let state = BioStateWrite {
            body_fat: needs.weight,
            muscle: needs.muscle,
            stomach_fullness: stomach.stomach_fullness,
            treat_satiation: stomach.treat_satiation,
            energy_balance: metabolic.energy_balance,
            social_battery: social.level,
            trust: trust.value(),
            affect: [affect.joy, affect.fear, affect.anger],
        }
        .sanitized();

        let profile = self.world.cat_profile();
        let bmr = bmr_per_hour(&profile, state.muscle, &core_tuning);
        let cap = self.world.capability_view();
        let belly_unlocked = trust.is_belly_unlocked(
            affect.anger,
            social.overstimulated,
            social.level <= core_tuning.social_enter_fatigue,
            false,
        );

        let habits_snap = PlayHabitsSnapshot {
            yarn_ball: habits.yarn_ball,
            peek_box: habits.peek_box,
            sunbath: habits.sunbath,
            cozy_nest: habits.cozy_nest,
            scratch_break: habits.scratch_break,
        }
        .sanitized();

        let telemetry = BioTelemetrySnapshot {
            bmr_per_hour: bmr,
            energy_balance: state.energy_balance,
            daily_active_kcal: clamp_finite(metabolic.daily_active_kcal(), 0.0, 2000.0, 0.0),
            effective_softness: cap.effective_softness,
            effective_dependency: cap.effective_dependency,
            effective_lively: cap.effective_lively,
            habits: habits_snap,
            owner_peak_hour_offset: clamp_finite(
                self.world.circadian_tracker().offset_hours(),
                OWNER_PEAK_OFFSET_RANGE.0,
                OWNER_PEAK_OFFSET_RANGE.1,
                0.0,
            ),
            overstimulated: social.overstimulated,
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
                let mut next = self.bio_debug_tuning();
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
        let before_trust = self.world.trust_state().value();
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
        self.world.debug_set_bio_state(
            clean.stomach_fullness,
            clean.treat_satiation,
            clean.energy_balance,
            clean.social_battery,
            clean.trust,
        );

        let after_trust = self.world.trust_state().value();
        let entry = BioAuditEntry::new(BioAuditEvent::DebugStateWrite, "manual_write")
            .with_field(BioAuditField::delta(
                "body_fat",
                before_fat,
                clean.body_fat,
                1,
            ))
            .with_field(BioAuditField::float("muscle", clean.muscle, 1))
            .with_field(BioAuditField::delta("trust", before_trust, after_trust, 1))
            .with_field(BioAuditField::float(
                "social_battery",
                self.world.social_battery().level,
                2,
            ))
            .with_field(BioAuditField::float(
                "energy_balance",
                self.world.metabolic_tracker().energy_balance,
                1,
            ))
            .with_field(BioAuditField::bool("persisted", false));
        self.emit_bio_audit(entry);
        Ok(format!(
            "已写入生理状态（体脂 {:.1} / 肌肉 {:.1} / 信任 {:.1}，仅内存生效）",
            clean.body_fat, clean.muscle, after_trust
        ))
    }

    fn apply_bio_tuning_override(&mut self, raw: BioTuning, reason: &str) -> String {
        let prev = self.bio_debug_tuning();
        let clean = raw.sanitized();
        self.world.set_bio_tuning(to_core_tuning(clean));
        let next = self.bio_debug_tuning();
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
        let prev = self.bio_debug_tuning();
        self.world.set_bio_tuning(CoreBioTuning::default());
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

fn to_core_tuning(raw: BioTuning) -> CoreBioTuning {
    let clean = raw.sanitized();
    let mut core = CoreBioTuning::from_growth_pace(clean.growth_pace);
    core.kcal_per_fat_gain = clean.fat_gain_kcal_base / core.growth_pace;
    core.kcal_per_fat_burn = clean.fat_burn_kcal_base / core.growth_pace;
    core.energy_deadband_kcal = clean.energy_deadzone_kcal;
    core.meal_refuse_fullness = clean.meal_refuse_fullness;
    core.treat_refuse_satiation = clean.treat_refuse_satiation;
    core.social_pet_drain_per_sec = clean.social_battery_drain_per_sec;
    core.trust_daily_cap_override = clean.trust_daily_cap_override;
    core.sanitize();
    core
}

fn from_core_tuning(core: CoreBioTuning) -> BioTuning {
    let clean = core.sanitized();
    BioTuning {
        growth_pace: clean.growth_pace,
        fat_gain_kcal_base: clean.kcal_per_fat_gain * clean.growth_pace,
        fat_burn_kcal_base: clean.kcal_per_fat_burn * clean.growth_pace,
        energy_deadzone_kcal: clean.energy_deadband_kcal,
        meal_refuse_fullness: clean.meal_refuse_fullness,
        treat_refuse_satiation: clean.treat_refuse_satiation,
        social_battery_drain_per_sec: clean.social_pet_drain_per_sec,
        trust_daily_cap_override: clean.trust_daily_cap_override,
    }
    .sanitized()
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
    } else if first == "feed" {
        let outcome = find_kv(&tokens[1..], "outcome");
        let ev = outcome
            .and_then(parse_feed_outcome)
            .unwrap_or_else(|| fallback_event(level));
        (ev, outcome.unwrap_or("feed"), 1)
    } else if first == "social" {
        let transition = find_kv(&tokens[1..], "transition");
        let ev = transition
            .and_then(parse_bio_event)
            .unwrap_or_else(|| fallback_event(level));
        (ev, "social_battery", 1)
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
            } else if (k == "kind" && first == "self_care")
                || (k == "outcome" && first == "feed")
                || (k == "transition" && first == "social")
            {
                continue;
            } else {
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

fn find_kv<'a>(tokens: &[&'a str], key: &str) -> Option<&'a str> {
    tokens.iter().find_map(|tok| {
        tok.split_once('=')
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| v)
    })
}

fn parse_feed_outcome(raw: &str) -> Option<BioAuditEvent> {
    match raw {
        "eaten" => Some(BioAuditEvent::FeedEaten),
        "partial" => Some(BioAuditEvent::FeedPartial),
        "refused_full" => Some(BioAuditEvent::FeedRefusedFull),
        "refused_satiated" => Some(BioAuditEvent::FeedRefusedSatiated),
        _ => None,
    }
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
        "circadian_update" => Some(BioAuditEvent::CircadianUpdate),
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
