//! 生物共振 Phase 1 全链路引擎接线：胃容积与犯腻门控、BMR 与非对称代谢求解、社交电量迟滞与 L4 能力视图。

use crate::{
    affect::AffectChannel,
    behavior::MicroId,
    stats::{
        ActivityLevel, BioTuning, CapabilityView, CatProfile, Delta, FeedOutcome, FeedResult,
        FoodKind, GrowthPace, MetabolicActivityInput, MetabolicTracker, SocialBattery,
        SocialTransition, Stat, StomachState,
        bonding::{PlayTrustKind, TRUST_FEED_HUNGRY_MIN_HUNGER, TrustEvent},
    },
};

use super::*;

/// 单次 `Action::Play` 产生的活跃运动耗能（kcal），用于计入赤字与增肌分流门槛。
const PLAY_ACTIVE_KCAL: f32 = 25.0;
/// 单次 `Action::Stretch` 产生的轻量活动耗能（kcal）。
const STRETCH_ACTIVE_KCAL: f32 = 4.0;
/// 单次 `Action::Pet` 等效的舒适区连抚时长（毫秒），供社交电量耗电核算。
const DISCRETE_PET_EQUIV_MS: u64 = 1_500;

impl World {
    /// 组装当前实例的 L0 先天档案快照（供 BMR 求解器与 L4 能力视图消费）。
    pub fn cat_profile(&self) -> CatProfile {
        CatProfile {
            breed: self.breed,
            sex: self.sex,
            metabolic_state: self.metabolic_state,
            personality: self.personality,
            genes: self.stats.genes,
            taste_profile: self.taste_profile.clone(),
            age_months: self.age_months,
        }
    }

    /// 组装无堆分配的轻量 L0 档案（`bmr_per_hour` 与 `CapabilityView` 不消费 `taste_profile`，避免高频步进克隆 `BTreeMap`）。
    pub(super) fn cat_profile_light(&self) -> CatProfile {
        CatProfile {
            breed: self.breed,
            sex: self.sex,
            metabolic_state: self.metabolic_state,
            personality: self.personality,
            genes: self.stats.genes,
            taste_profile: crate::stats::TasteProfile(std::collections::BTreeMap::new()),
            age_months: self.age_months,
        }
    }

    /// 现算 L4 只读实时能力快照（汇聚体脂三段曲线、气质调制、社交电量与微天气联动）。
    pub fn capability_view(&self) -> CapabilityView {
        let needs = self.stats.needs();
        let profile = self.cat_profile_light();
        CapabilityView::derive(
            &needs,
            &profile,
            self.affect,
            self.social_battery,
            self.weather.kind(),
            self.trust.value(),
        )
    }

    /// 当前纯内存生物共振调参表（默认 `5.0×` 标准桌宠档）。
    pub fn bio_tuning(&self) -> BioTuning {
        self.bio_tuning
    }

    /// 覆盖纯内存生物共振调参表并立即清洗状态（永不写入 `Snapshot`）。
    pub fn set_bio_tuning(&mut self, tuning: BioTuning) {
        self.bio_tuning = tuning.sanitized();
        self.stomach.sanitize();
        self.metabolic.sanitize(&self.bio_tuning);
        self.social_battery.sanitize(&self.bio_tuning);
    }

    /// 切换 L1 养成节奏档位（`Slow 1.0×` / `Gentle 2.5×` / `Standard 5.0×`），仅影响后续增量。
    pub fn set_growth_pace(&mut self, pace: GrowthPace) {
        self.bio_tuning.set_growth_pace(pace.multiplier());
        self.metabolic.sanitize(&self.bio_tuning);
    }

    /// 供 T6 调试面板直接覆写仅内存生理状态（胃充盈、零食犯腻、能量结余池、社交电量与长期信任）。
    pub fn debug_set_bio_state(
        &mut self,
        stomach_fullness: f32,
        treat_satiation: f32,
        energy_balance_kcal: f32,
        social_battery: f32,
        trust: f32,
    ) {
        self.stomach.stomach_fullness = stomach_fullness;
        self.stomach.treat_satiation = treat_satiation;
        self.stomach.sanitize();

        self.metabolic.energy_balance = energy_balance_kcal;
        self.metabolic.sanitize(&self.bio_tuning);

        let over =
            social_battery.is_finite() && social_battery <= self.bio_tuning.social_enter_fatigue;
        self.social_battery = SocialBattery::new(social_battery, over, &self.bio_tuning);

        self.trust.set_value(trust);
    }

    /// 只读访问 L3 胃容积、待消化热量与零食犯腻状态。
    pub fn stomach(&self) -> &StomachState {
        &self.stomach
    }

    /// 只读访问能量结余池与滑动 24h 非对称代谢追踪器。
    pub fn metabolic_tracker(&self) -> &MetabolicTracker {
        &self.metabolic
    }

    /// 只读访问社交电量迟滞状态机。
    pub fn social_battery(&self) -> SocialBattery {
        self.social_battery
    }

    /// 返回 Phase 1 生物门控累计事件计数 `(feed_refusals, treat_satiation_events, social_fatigue_events)`。
    pub fn bio_counters(&self) -> (u32, u32, u32) {
        (
            self.feed_refusal_count,
            self.treat_satiation_events,
            self.social_fatigue_count,
        )
    }

    /// 将当前主行为与活跃舞台互动映射为四档代谢活动倍率。
    pub(super) fn activity_level(&self) -> ActivityLevel {
        if self.behavior.current == Behavior::Sleep || self.nest_occupied() {
            return ActivityLevel::Resting;
        }
        if matches!(
            self.behavior.current,
            Behavior::Jump | Behavior::ChaseCursor | Behavior::ChasePeer | Behavior::Pounce
        ) || self.laser_active()
            || self.yarn_active()
            || self.peek_box_active()
            || self.scratch_break_active()
            || self.hand_play.is_paw_swipe()
        {
            return ActivityLevel::Vigorous;
        }
        if matches!(
            self.behavior.current,
            Behavior::Walk
                | Behavior::Type
                | Behavior::Stretch
                | Behavior::Knead
                | Behavior::Greet
                | Behavior::Nuzzle
        ) {
            return ActivityLevel::Moderate;
        }
        ActivityLevel::Calm
    }

    /// 注入经当前气质（`boldness` / `effective_softness`）调制的三元瞬时情绪脉冲。
    pub(super) fn apply_modulated_affect(&mut self, channel: AffectChannel, raw_delta: f32) {
        let aff_mod = self.capability_view().affect_mod;
        self.affect
            .apply_modulated_impulse(channel, raw_delta, aff_mod);
    }

    /// 按当前胆量调制的惊恐半衰期推进瞬时情绪衰减。
    pub(super) fn tick_affect_modulated(&mut self, dt_ms: u64) {
        if dt_ms == 0
            || (self.affect.joy == 0.0 && self.affect.fear == 0.0 && self.affect.anger == 0.0)
        {
            return;
        }
        let aff_mod = self.capability_view().affect_mod;
        self.affect.tick_modulated(dt_ms, aff_mod);
    }

    /// 推进单拍生理演化：腺苷饥渴疲劳仍由 `Stats` 驱动，体脂与肌肉改由 `Stomach` + `MetabolicTracker` 权威结算。
    pub(super) fn step_bio_metabolism(&mut self, body: BodyState, dt_ms: u64) {
        let activity = match body {
            BodyState::Sleeping => ActivityLevel::Resting,
            BodyState::Awake => self.activity_level(),
        };
        self.step_bio_metabolism_with_activity(body, activity, dt_ms);
    }

    /// 按显式活动档位推进单拍生理演化（供无头 60s 仿真使用，避免短照顾反应在无 `step_actions` 时跨步滞留）。
    pub(super) fn step_bio_metabolism_with_activity(
        &mut self,
        body: BodyState,
        activity: ActivityLevel,
        dt_ms: u64,
    ) {
        let before_weight = self.stats.get(Stat::Weight);
        let before_muscle = self.stats.get(Stat::Muscle);

        self.stats
            .advance_adenosine(body, dt_ms, self.behavior.adenosine_rates());

        let digest = if self.stomach.stomach_fullness == 0.0
            && self.stomach.stomach_kcal == 0.0
            && self.stomach.treat_satiation == 0.0
        {
            crate::stats::DigestionStep::default()
        } else {
            self.stomach.digest(body, dt_ms, &self.bio_tuning)
        };
        let current_steps = self.pedometer_snapshot().steps_today;
        let steps_delta = if current_steps >= self.metabolic_last_steps {
            current_steps - self.metabolic_last_steps
        } else {
            current_steps
        };
        self.metabolic_last_steps = current_steps;

        let profile = self.cat_profile_light();
        let outcome = self.metabolic.step_activity(
            MetabolicActivityInput {
                profile: &profile,
                body_fat: before_weight,
                muscle: before_muscle,
                activity,
                drained_kcal: digest.drained_kcal,
                steps_delta,
                extra_active_kcal: 0.0,
                dt_ms,
            },
            &self.bio_tuning,
        );

        let mut needs = self.stats.needs();
        needs.hunger = (needs.hunger + digest.hunger_delta).clamp(0.0, 100.0);
        needs.weight = (before_weight + outcome.body_fat_delta).clamp(0.0, 100.0);
        needs.muscle = (before_muscle + outcome.muscle_delta).clamp(0.0, 100.0);
        needs.health = (needs.health + outcome.health_delta).clamp(0.0, 100.0);
        self.stats.restore_needs(needs);
    }

    /// 通过 `StomachState` 胃容积与零食犯腻门控执行一次投喂，拒食时零热量、零开心、零 `Joy` 并写 `bio` 日志。
    pub(super) fn apply_bio_feed(
        &mut self,
        kind: FoodKind,
        base_happiness: f32,
        base_joy: f32,
    ) -> (FeedResult, Vec<Effect>) {
        let current_hunger = self.stats.get(Stat::Hunger);
        let res =
            self.stomach
                .feed_kind(kind, current_hunger, &self.taste_profile, &self.bio_tuning);
        let mut effects = Vec::new();
        if !res.outcome.is_accepted() {
            self.feed_refusal_count = self.feed_refusal_count.saturating_add(1);
            if res.outcome == FeedOutcome::RefusedSatiated {
                self.treat_satiation_events = self.treat_satiation_events.saturating_add(1);
            }
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "feed outcome={} food={} fullness={:.2} satiation={:.2} joy_scale=0.00 kcal=0.0",
                    res.outcome.as_str(),
                    kind.id(),
                    self.stomach.stomach_fullness,
                    self.stomach.treat_satiation,
                ),
            });
            return (res, effects);
        }

        let is_treat = matches!(kind, FoodKind::TreatFish | FoodKind::TreatTube);
        let satiated_treat = is_treat && self.stomach.treat_satiation > res.satiation_added + 1e-4;
        if satiated_treat {
            self.treat_satiation_events = self.treat_satiation_events.saturating_add(1);
        }

        self.stats.apply_deltas(&[
            Delta {
                stat: Stat::Hunger,
                amount: res.immediate_hunger_delta,
            },
            Delta {
                stat: Stat::Thirst,
                amount: res.thirst_delta,
            },
            Delta {
                stat: Stat::Health,
                amount: res.health_delta,
            },
            Delta {
                stat: Stat::Happiness,
                amount: base_happiness * res.joy_scale,
            },
        ]);
        self.apply_modulated_affect(AffectChannel::Joy, base_joy * res.joy_scale);

        if res.outcome == FeedOutcome::Partial || satiated_treat {
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "feed outcome={} food={} fullness={:.2} satiation={:.2} joy_scale={:.2} kcal={:.1}",
                    res.outcome.as_str(),
                    kind.id(),
                    self.stomach.stomach_fullness,
                    self.stomach.treat_satiation,
                    res.joy_scale,
                    res.kcal_added,
                ),
            });
        }
        (res, effects)
    }

    /// 统一处理 `Action` 的生理、社交电量与长期信任结算，返回 `(是否被接受, bio 审计日志列表)`。
    pub(super) fn apply_bio_action(&mut self, action: Action, now: MonoMs) -> (bool, Vec<Effect>) {
        self.apply_bio_action_with_play_kind(action, PlayTrustKind::HandPlay, now)
    }

    /// 统一处理 `Action` 的生理、社交电量与长期信任结算，支持指定陪玩信任通道（如激光红点）。
    pub(super) fn apply_bio_action_with_play_kind(
        &mut self,
        action: Action,
        play_kind: PlayTrustKind,
        now: MonoMs,
    ) -> (bool, Vec<Effect>) {
        match action {
            Action::Eat => {
                let hunger_before = self.stats.get(Stat::Hunger);
                let (res, mut fx) = self.apply_bio_feed(FoodKind::Meal, 6.0, 0.15);
                if res.outcome.is_accepted() && hunger_before >= TRUST_FEED_HUNGRY_MIN_HUNGER {
                    fx.extend(self.apply_trust_event(TrustEvent::FeedHungry, now));
                }
                (res.outcome.is_accepted(), fx)
            }
            Action::Drink => {
                let (res, mut fx) = self.apply_bio_feed(FoodKind::Water, 2.0, 0.08);
                if res.outcome.is_accepted() {
                    fx.extend(self.apply_trust_event(TrustEvent::DrinkTogether, now));
                }
                (res.outcome.is_accepted(), fx)
            }
            Action::Snack => {
                let (res, fx) = self.apply_bio_feed(FoodKind::TreatTube, 10.0, 0.22);
                (res.outcome.is_accepted(), fx)
            }
            Action::Play => {
                let pace_scale = (self.bio_tuning.growth_pace / 5.0).clamp(0.2, 2.0);
                self.stats.apply_deltas(&[
                    Delta {
                        stat: Stat::Happiness,
                        amount: 18.0,
                    },
                    Delta {
                        stat: Stat::Fatigue,
                        amount: 9.0,
                    },
                    Delta {
                        stat: Stat::Hunger,
                        amount: 6.0,
                    },
                    Delta {
                        stat: Stat::Thirst,
                        amount: 7.0,
                    },
                    Delta {
                        stat: Stat::Muscle,
                        amount: 0.38 * pace_scale,
                    },
                    Delta {
                        stat: Stat::Health,
                        amount: 1.2,
                    },
                ]);
                self.metabolic.record_active_kcal(PLAY_ACTIVE_KCAL);
                self.metabolic
                    .add_energy_kcal(-PLAY_ACTIVE_KCAL, &self.bio_tuning);
                self.apply_modulated_affect(AffectChannel::Joy, 0.30);
                let (_, mut fx) = self.drain_social_play(now);
                fx.extend(self.apply_trust_event(TrustEvent::PlayInteract(play_kind), now));
                (true, fx)
            }
            Action::Stretch => {
                let pace_scale = (self.bio_tuning.growth_pace / 5.0).clamp(0.2, 2.0);
                self.stats.apply_deltas(&[
                    Delta {
                        stat: Stat::Happiness,
                        amount: 4.0,
                    },
                    Delta {
                        stat: Stat::Fatigue,
                        amount: -5.0,
                    },
                    Delta {
                        stat: Stat::Muscle,
                        amount: 0.15 * pace_scale,
                    },
                    Delta {
                        stat: Stat::Health,
                        amount: 0.6,
                    },
                ]);
                self.metabolic.record_active_kcal(STRETCH_ACTIVE_KCAL);
                self.metabolic
                    .add_energy_kcal(-STRETCH_ACTIVE_KCAL, &self.bio_tuning);
                self.apply_modulated_affect(AffectChannel::Joy, 0.10);
                (true, Vec::new())
            }
            Action::Pet => {
                let was_over = self.social_battery.overstimulated;
                if !was_over {
                    self.stats.apply_deltas(&[
                        Delta {
                            stat: Stat::Happiness,
                            amount: 5.0,
                        },
                        Delta {
                            stat: Stat::Health,
                            amount: 0.4,
                        },
                    ]);
                    self.apply_modulated_affect(AffectChannel::Joy, 0.18);
                }
                let (_, mut fx) = self.drain_social_petting(DISCRETE_PET_EQUIV_MS, now);
                if was_over {
                    self.bio_phase2.on_force_pet();
                    fx.extend(self.apply_trust_event(TrustEvent::OverstimulatedForcePet, now));
                } else if !self.social_battery.overstimulated {
                    fx.extend(self.apply_trust_event(TrustEvent::ComfortPurr, now));
                    self.trust.end_pet_session();
                }
                (!was_over, fx)
            }
        }
    }

    /// 舒适区持续抚摸消耗社交电量；跌破 `<= 0.20` 进入过刺激疲劳态并触发甩尾走开理毛。
    pub(super) fn drain_social_petting(
        &mut self,
        dt_ms: u64,
        now: MonoMs,
    ) -> (SocialTransition, Vec<Effect>) {
        let softness = self.capability_view().effective_softness;
        let trans = self.social_battery.drain_petting(
            dt_ms,
            softness,
            self.trust.value(),
            &self.bio_tuning,
        );
        self.handle_social_transition(trans, now)
    }

    /// 高频逗猫（拍爪 / 激光扑击 / 玩耍）单次消耗社交电量。
    pub(super) fn drain_social_play(&mut self, now: MonoMs) -> (SocialTransition, Vec<Effect>) {
        let trans = self.social_battery.drain_play(&self.bio_tuning);
        self.handle_social_transition(trans, now)
    }

    /// 无接触静置自然恢复社交电量（睡眠双倍），回升至 `>= 0.55` 解除过刺激疲劳态。
    pub(super) fn recover_social_battery(
        &mut self,
        body: BodyState,
        dt_ms: u64,
    ) -> (SocialTransition, Vec<Effect>) {
        if dt_ms == 0 || (self.social_battery.level >= 1.0 && !self.social_battery.overstimulated) {
            return (SocialTransition::None, Vec::new());
        }
        let trans = self.social_battery.recover(body, dt_ms, &self.bio_tuning);
        let mut effects = Vec::new();
        if trans == SocialTransition::Recovered {
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "social transition={} level={:.2} overstimulated=false",
                    trans.as_str(),
                    self.social_battery.level,
                ),
            });
        }
        (trans, effects)
    }

    fn handle_social_transition(
        &mut self,
        trans: SocialTransition,
        now: MonoMs,
    ) -> (SocialTransition, Vec<Effect>) {
        let mut effects = Vec::new();
        if trans == SocialTransition::EnteredFatigue {
            self.social_fatigue_count = self.social_fatigue_count.saturating_add(1);
            self.bio_phase2.on_overstimulated_entered(now);
            self.on_social_overstimulated(now);
            effects.push(Effect::Log {
                level: LogLevel::Info,
                target: "bio".into(),
                message: format!(
                    "social transition={} level={:.2} overstimulated=true",
                    trans.as_str(),
                    self.social_battery.level,
                ),
            });
        }
        (trans, effects)
    }

    /// 进入社交过刺激疲劳态时：轻甩尾并切入 `Behavior::Groom` 自我整理冷静。
    fn on_social_overstimulated(&mut self, now: MonoMs) {
        if self.onboard.is_some()
            || self.depart.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.behavior.is_physical()
        {
            return;
        }
        let _ = self.behavior.force_micro(MicroId::TailTipFlick, None);
        if !self.perception.is_quiet() && !self.do_not_disturb {
            self.perform_behavior(Behavior::Groom, now);
            self.current_rig = None;
        }
    }
}
