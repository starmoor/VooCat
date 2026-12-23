//! 行为状态机的昼夜节律访问器、清醒预算计算、离线腺苷补算及调制单测。

use super::*;

impl super::super::BehaviorState {
    /// 更新运行时注入的本地小时（`0..=23`；越界视为清空并回退白天中性）。
    pub fn set_local_hour(&mut self, hour: u8) {
        self.runner.local_hour = (hour < 24).then_some(hour);
    }

    /// 同步长期信任对被拎起行为微动作（`HeldCurl` / `ScruffStruggle`）的权重倍率。
    pub fn set_held_weight_mod(&mut self, weight_mod: crate::stats::bonding::HeldWeightMod) {
        self.micros.set_held_weight_mod(weight_mod);
    }

    /// 当前已注入的本地小时（未注入时为 `None`）。
    pub fn local_hour(&self) -> Option<u8> {
        self.runner.local_hour
    }

    /// 当前生效的昼夜时段（未注入时为 `DayPhase::Neutral`）。
    pub fn day_phase(&self) -> DayPhase {
        self.runner
            .local_hour
            .map_or(DayPhase::Neutral, DayPhase::from_local_hour)
    }

    /// 当前本地小时对应的腺苷积累/清除倍率。
    pub fn adenosine_rates(&self) -> AdenosineRates {
        circadian_adenosine_rates(self.runner.local_hour)
    }

    /// 结合昼夜节律后的有效清醒预算（毫秒）；中性时段与原始 `awake_budget_ms` 完全一致。
    pub fn effective_awake_budget_ms(&self) -> u64 {
        self.awake_budget_for_fatigue(0.0)
    }

    /// 结合昼夜节律与腺苷睡眠压力后的有效清醒预算（毫秒）。
    pub(in super::super) fn awake_budget_for_fatigue(&self, fatigue: f32) -> u64 {
        let phase = self.day_phase();
        let factor = circadian_awake_factor(phase) * (1.0 - 0.35 * sleep_pressure(fatigue, phase));
        if (factor - 1.0).abs() < f32::EPSILON {
            self.awake_budget_ms
        } else {
            ((self.awake_budget_ms as f64) * f64::from(factor))
                .round()
                .max(1.0) as u64
        }
    }

    /// 按小时分段补算离线睡眠期间的腺苷清除（终点为当前已注入本地小时；未注入时按中性倍率推进）。
    pub(crate) fn catch_up_adenosine(&self, stats: &mut Stats, slept_ms: u64) {
        const HOUR_MS: u64 = 3_600_000;
        let Some(end_hour) = self.runner.local_hour else {
            stats.advance_adenosine(BodyState::Sleeping, slept_ms, AdenosineRates::NEUTRAL);
            return;
        };
        if slept_ms == 0 {
            return;
        }
        let chunks = slept_ms.div_ceil(HOUR_MS);
        let first = slept_ms % HOUR_MS;
        let mut rem = slept_ms;
        for i in 0..chunks {
            let step = if i == 0 && first != 0 {
                first
            } else {
                HOUR_MS.min(rem)
            };
            rem -= step;
            let offset = (chunks - i) % 24;
            let hour = ((u64::from(end_hour) + 24 - offset) % 24) as u8;
            let rates = circadian_adenosine_rates(Some(hour));
            stats.advance_adenosine(BodyState::Sleeping, step, rates);
        }
    }

    #[cfg(test)]
    pub(crate) fn force_wander_due(&mut self) {
        self.wander_idle_ms = self.wander_target_ms;
    }

    #[cfg(test)]
    pub(crate) fn set_awake_ms_for_test(&mut self, ms: u64) {
        self.awake_ms = ms;
    }
}

#[cfg(test)]
mod tests {
    use super::keyboard_mash_mod;

    #[test]
    fn keyboard_mash_mod_scales_smoothly_without_step_jump() {
        let low = keyboard_mash_mod(50.0, 0.20);
        let mid = keyboard_mash_mod(50.0, 0.55);
        let below = keyboard_mash_mod(50.0, 0.74);
        let above = keyboard_mash_mod(50.0, 0.76);
        let high = keyboard_mash_mod(50.0, 1.0);
        assert!((low - 1.0).abs() < 1e-5 && (high - 2.0).abs() < 1e-5);
        assert!(low < mid && mid < below && below < above && above < high);
        assert!(above - below < 0.05, "0.75 附近应平滑过渡而非阶跃跳变");
        assert!((keyboard_mash_mod(50.0, f32::NAN) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn sleep_pressure_modulates_budget_and_yawn_pct_smoothly() {
        use super::{DayPhase, roll_sleep_budget_ms, sleep_pressure, sleep_yawn_pct};
        assert_eq!(sleep_pressure(20.0, DayPhase::Neutral), 0.0);
        assert_eq!(sleep_pressure(f32::NAN, DayPhase::LateNight), 0.0);
        assert!(
            sleep_pressure(55.0, DayPhase::LateNight) > sleep_pressure(55.0, DayPhase::Morning)
        );

        let rested = roll_sleep_budget_ms(123, 20.0, DayPhase::Morning);
        let tired_late = roll_sleep_budget_ms(123, 75.0, DayPhase::LateNight);
        assert!(
            tired_late > rested,
            "tired_late={tired_late} > rested={rested}"
        );

        assert!(sleep_yawn_pct(70.0, DayPhase::Neutral) > sleep_yawn_pct(20.0, DayPhase::Neutral));
        assert!(sleep_yawn_pct(100.0, DayPhase::LateNight) <= 95);
    }
}
