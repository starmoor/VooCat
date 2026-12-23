//! L4 只读实时能力快照（CapabilityView）：汇聚生理、体脂三段曲线、气质与情绪调制为统一边界出口。

use crate::affect::Affect;
use crate::event::WeatherKind;

use super::metabolic::{BodyFatZone, fat_curve_effect};
use super::social::{AffectModulation, SocialBattery, WeatherBioModifiers};
use super::{BodyCondition, CatProfile, MIN_AGE_MONTHS, MoodTone, Needs, clamp, sanitize_age};

/// 构建 L4 `CapabilityView` 所需的只读输入视图。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapabilityInput<'a> {
    pub needs: &'a Needs,
    pub profile: &'a CatProfile,
    pub affect: Affect,
    pub social: SocialBattery,
    pub weather: WeatherKind,
    /// L1 慢速信任（`0.0..=100.0`，新领养默认基线 `35.0`）。
    pub trust: f32,
}

/// L4 只读实时能力视图：行为树、渲染、AI 对话与后续运动/成长系统统一消费的唯一生理边界出口。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapabilityView {
    /// 实时有效活泼度（`3.0..=100.0`，不因重度肥胖锁死为 0）。
    pub effective_lively: f32,
    /// 实时有效慵懒度（`0.0..=97.0`，恒为 `100.0 - effective_lively`）。
    pub effective_lazy: f32,
    /// 实时有效性格软硬（`0.0..=100.0`，高值更软萌好 rua，低值更硬朗独立）。
    pub effective_softness: f32,
    /// 实时有效恋食/亲人依赖度（`0.0..=100.0`）。
    pub effective_dependency: f32,
    /// 性格对瞬时三元情绪的调制倍率。
    pub affect_mod: AffectModulation,
    /// 综合体能包络（`0.05..=1.0`，供运动与长跳筛选消费）。
    pub physical_stamina: f32,
    /// 跳跃高度能力缩放（`0.45..=1.25`，精壮高肌猫更爱挑战高窗）。
    pub jump_height_scale: f32,
    /// 冲刺/追逐速度能力缩放（`0.50..=1.25`）。
    pub sprint_speed_scale: f32,
    /// 落地沉重感系数（`0.60..=1.65`，驱动压扁深度与扬尘幅度）。
    pub landing_heaviness: f32,
    /// 综合睡眠压力（`0.0..=1.0`，叠加微天气偏移）。
    pub sleep_pressure: f32,
    /// 估算体重（千克，叠加品种与性别骨架缩放）。
    pub body_weight_kg: f32,
    /// 体脂率三段气质分区。
    pub body_fat_zone: BodyFatZone,
    /// 公开体态分级。
    pub body_condition: BodyCondition,
    /// 慢速长期心境底色。
    pub mood_tone: MoodTone,
    /// 当前是否处于社交过刺激疲劳态。
    pub overstimulated: bool,
    /// 清洗后的当前社交电量（`0.0..=1.0`）。
    pub social_battery: f32,
    /// 当前桌面微天气的轻量联动因子。
    pub weather_mod: WeatherBioModifiers,
    /// Phase 3 预留：脂肪供能比例（`0.0..=1.0`）。
    pub fat_oxidation_ratio: f32,
    /// Phase 4 预留：睡眠修复与恢复速率系数（`0.50..=1.30`）。
    pub recovery_rate: f32,
}

impl CapabilityView {
    /// 从打包输入集合现算 L4 只读能力快照，保证全部输出有限且严格有界。
    pub fn from_input(input: CapabilityInput<'_>) -> Self {
        Self::derive(
            input.needs,
            input.profile,
            input.affect,
            input.social,
            input.weather,
            input.trust,
        )
    }

    /// 由生理 `Needs`、先天档案、瞬时情绪、社交电量、微天气与信任值现算 L4 只读能力快照。
    pub fn derive(
        needs: &Needs,
        profile: &CatProfile,
        affect: Affect,
        social: SocialBattery,
        weather: WeatherKind,
        trust: f32,
    ) -> Self {
        let sanitized_needs = Needs {
            hunger: clamp(needs.hunger),
            thirst: clamp(needs.thirst),
            fatigue: clamp(needs.fatigue),
            weight: clamp(needs.weight),
            happiness: clamp(needs.happiness),
            health: clamp(needs.health),
            muscle: clamp(needs.muscle),
        };
        let p = profile.personality.sanitized();
        let age_months = sanitize_age(profile.age_months);
        let affect = affect.sanitized();
        let trust = clamp(trust);
        let social_battery = if social.level.is_finite() {
            social.level.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let weather_mod = WeatherBioModifiers::for_weather(weather);

        let fat = sanitized_needs.weight;
        let muscle = sanitized_needs.muscle;
        let fatigue = sanitized_needs.fatigue;
        let health = sanitized_needs.health;
        let hunger = sanitized_needs.hunger;
        let fat_curve = fat_curve_effect(fat);

        let base_lively = 50.0 + (p.temperament - 50.0) * 0.55;
        let age_delta = age_lively_offset(age_months);
        let muscle_delta = ((muscle - 35.0) / 65.0) * 12.0;
        let fatigue_delta =
            -((fatigue - 25.0).max(0.0) / 75.0) * 28.0 * fat_curve.fatigue_burden_mult;
        let health_delta = -((75.0 - health).max(0.0) / 75.0) * 26.0;
        let affect_delta = affect.joy * 6.0 - affect.fear * 10.0;

        let effective_lively = (base_lively
            + age_delta
            + fat_curve.lively_delta
            + muscle_delta
            + fatigue_delta
            + health_delta
            + weather_mod.lively_offset
            + affect_delta)
            .clamp(3.0, 100.0);
        let effective_lazy = (100.0 - effective_lively).clamp(0.0, 97.0);

        let effective_softness = (50.0 + profile.softness_offset() - 0.35 * (p.boldness - 50.0)
            + fat_curve.softness_delta)
            .clamp(0.0, 100.0);

        let hunger_dep_nudge = ((hunger - 50.0).max(0.0) / 50.0) * 8.0;
        let effective_dependency =
            (0.55 * p.affectionate + 0.45 * trust + fat_curve.dependency_delta + hunger_dep_nudge)
                .clamp(0.0, 100.0);

        let affect_mod = AffectModulation::from_traits(p.boldness, effective_softness);

        let muscle_norm = muscle / 100.0;
        let fatigue_factor =
            (1.0 - (fatigue / 100.0) * 0.65 * fat_curve.fatigue_burden_mult).clamp(0.15, 1.0);
        let fat_penalty = ((fat - 45.0).max(0.0) / 55.0) * 0.45;
        let health_factor = (0.45 + 0.55 * (health / 100.0)).clamp(0.45, 1.0);
        let physical_stamina =
            ((0.45 + 0.55 * muscle_norm - fat_penalty) * fatigue_factor * health_factor)
                .clamp(0.05, 1.0);

        let jump_height_scale = (0.85 + 0.35 * ((muscle - 35.0) / 65.0)
            - 0.40 * ((fat - 40.0).max(0.0) / 60.0)
            - 0.15 * (fatigue / 100.0))
            .clamp(0.45, 1.25);

        let sprint_speed_scale = (0.90 + 0.30 * ((muscle - 35.0) / 65.0)
            - 0.35 * ((fat - 40.0).max(0.0) / 60.0)
            - 0.15 * (fatigue / 100.0))
            .clamp(0.50, 1.25);

        let body_weight_kg = sanitized_needs.body_weight_kg_for_profile(profile);
        let landing_heaviness = (body_weight_kg / 4.5).clamp(0.60, 1.65);

        let sleep_pressure = (fatigue / 100.0 + weather_mod.sleep_pressure_offset).clamp(0.0, 1.0);
        let fat_oxidation_ratio =
            (0.30 + (hunger / 100.0) * 0.25 + (fat / 100.0) * 0.10).clamp(0.0, 1.0);
        let recovery_rate =
            ((0.75 + 0.45 * (health / 100.0)) / fat_curve.fatigue_burden_mult).clamp(0.50, 1.30);

        Self {
            effective_lively,
            effective_lazy,
            effective_softness,
            effective_dependency,
            affect_mod,
            physical_stamina,
            jump_height_scale,
            sprint_speed_scale,
            landing_heaviness,
            sleep_pressure,
            body_weight_kg,
            body_fat_zone: fat_curve.zone,
            body_condition: BodyCondition::from_body(fat, muscle),
            mood_tone: MoodTone::from_needs(&sanitized_needs),
            overstimulated: social.overstimulated,
            social_battery,
            weather_mod,
            fat_oxidation_ratio,
            recovery_rate,
        }
    }

    /// 校验全部浮点派生字段是否严格有限且落在契约闭区间内。
    pub fn is_all_finite_and_bounded(&self) -> bool {
        let fields = [
            (self.effective_lively, 3.0, 100.0),
            (self.effective_lazy, 0.0, 97.0),
            (self.effective_softness, 0.0, 100.0),
            (self.effective_dependency, 0.0, 100.0),
            (self.affect_mod.fear_impulse_mult, 0.65, 1.35),
            (self.affect_mod.fear_half_life_mult, 0.75, 1.25),
            (self.affect_mod.anger_impulse_mult, 0.70, 1.30),
            (self.affect_mod.joy_impulse_mult, 0.80, 1.20),
            (self.physical_stamina, 0.05, 1.0),
            (self.jump_height_scale, 0.45, 1.25),
            (self.sprint_speed_scale, 0.50, 1.25),
            (self.landing_heaviness, 0.60, 1.65),
            (self.sleep_pressure, 0.0, 1.0),
            (self.body_weight_kg, 1.5, 15.0),
            (self.social_battery, 0.0, 1.0),
            (self.fat_oxidation_ratio, 0.0, 1.0),
            (self.recovery_rate, 0.50, 1.30),
        ];
        fields
            .into_iter()
            .all(|(v, lo, hi)| v.is_finite() && (lo..=hi).contains(&v))
    }
}

fn age_lively_offset(months: f32) -> f32 {
    if months <= 12.0 {
        let t = (months - MIN_AGE_MONTHS) / (12.0 - MIN_AGE_MONTHS);
        24.0 - 10.0 * t.clamp(0.0, 1.0)
    } else if months <= 36.0 {
        let t = (months - 12.0) / 24.0;
        14.0 - 10.0 * t
    } else if months <= 96.0 {
        let t = (months - 36.0) / 60.0;
        4.0 - 12.0 * t
    } else {
        let t = ((months - 96.0) / 144.0).clamp(0.0, 1.0);
        -8.0 - 20.0 * t
    }
}
