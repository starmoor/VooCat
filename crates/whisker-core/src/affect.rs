//! 三元非对称瞬时情绪：维护 `joy` / `fear` / `anger` 三通道的冲抵互斥与指数衰减。
//! 独立于慢速生理 `Needs` 与 `mood`；`fear` 与 `anger` 可共存，`joy` 与 `max(fear, anger)` 满足 `joy + max(fear, anger) <= 1.0`。

/// 三元情绪通道标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AffectChannel {
    Joy,
    Fear,
    Anger,
}

/// 各通道自然回落到平静的半衰期（秒）。
const HALF_LIFE_JOY_SEC: f32 = 90.0;
const HALF_LIFE_FEAR_SEC: f32 = 45.0;
const HALF_LIFE_ANGER_SEC: f32 = 60.0;
/// 低于该阈值的残留情绪直接归零，避免浮点尾数长驻。
const EPSILON: f32 = 1e-4;
/// 单次 `tick` 参与衰减的最大步长（8 小时），防止溢出。
const MAX_TICK_MS: u64 = 8 * 3_600_000;

/// 三元非对称情绪状态；`(0, 0, 0)` 表示平静。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Affect {
    /// 开心（`0.0..=1.0`）。
    pub joy: f32,
    /// 惊恐（`0.0..=1.0`）。
    pub fear: f32,
    /// 愤怒（`0.0..=1.0`）。
    pub anger: f32,
}

impl Affect {
    /// 返回收进合法区间并满足 `joy + max(fear, anger) <= 1.0` 的副本。
    /// 若冲突，优先保留防护性的负向通道并压缩 `joy`。
    pub fn sanitized(self) -> Self {
        let mut joy = unit(self.joy);
        let fear = unit(self.fear);
        let anger = unit(self.anger);
        let neg = fear.max(anger);
        if joy + neg > 1.0 {
            joy = (1.0 - neg).max(0.0);
        }
        Self { joy, fear, anger }
    }

    /// 注入一次情绪脉冲；非有限输入静默忽略。
    /// 正向 `Joy` 会在超界时按比例压低 `fear` 与 `anger`；正向 `Fear`/`Anger` 会在超界时压低 `joy`，但彼此可共存。
    pub fn apply_impulse(&mut self, channel: AffectChannel, delta: f32) {
        if !delta.is_finite() || delta == 0.0 {
            return;
        }
        *self = self.sanitized();
        match channel {
            AffectChannel::Joy => {
                self.joy = (self.joy + delta).clamp(0.0, 1.0);
                if delta > 0.0 {
                    let neg = self.fear.max(self.anger);
                    let room = (1.0 - self.joy).max(0.0);
                    if neg > room && neg > 0.0 {
                        let scale = room / neg;
                        self.fear = (self.fear * scale).clamp(0.0, room);
                        self.anger = (self.anger * scale).clamp(0.0, room);
                    }
                }
            }
            AffectChannel::Fear => {
                self.fear = (self.fear + delta).clamp(0.0, 1.0);
                if delta > 0.0 {
                    self.cap_joy();
                }
            }
            AffectChannel::Anger => {
                self.anger = (self.anger + delta).clamp(0.0, 1.0);
                if delta > 0.0 {
                    self.cap_joy();
                }
            }
        }
    }

    fn cap_joy(&mut self) {
        let room = (1.0 - self.fear.max(self.anger)).max(0.0);
        if self.joy > room {
            self.joy = room;
        }
    }

    /// 注入经性格气质（`boldness` / `effective_softness`）调制的情绪脉冲；
    /// 正向脉冲乘以对应通道倍率，负向安抚脉冲保持原值，严格守恒 `joy + max(fear, anger) <= 1.0`。
    pub fn apply_modulated_impulse(
        &mut self,
        channel: AffectChannel,
        raw_delta: f32,
        modulation: crate::stats::AffectModulation,
    ) {
        if !raw_delta.is_finite() || raw_delta == 0.0 {
            return;
        }
        let delta = if raw_delta > 0.0 {
            modulation.scale_impulse(channel, raw_delta)
        } else {
            raw_delta
        };
        self.apply_impulse(channel, delta);
    }

    /// 按各通道半衰期向平静 `(0, 0, 0)` 做指数衰减。
    pub fn tick(&mut self, dt_ms: u64) {
        self.tick_modulated(dt_ms, crate::stats::AffectModulation::default());
    }

    /// 按 `boldness` 调制的惊恐半衰期向平静 `(0, 0, 0)` 做指数衰减。
    pub fn tick_modulated(&mut self, dt_ms: u64, modulation: crate::stats::AffectModulation) {
        if dt_ms == 0 {
            return;
        }
        let sec = dt_ms.min(MAX_TICK_MS) as f32 / 1000.0;
        let fear_mult = if modulation.fear_half_life_mult.is_finite() {
            modulation.fear_half_life_mult.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let decay = |v: f32, half_life: f32| {
            let next = unit(v) * 0.5_f32.powf(sec / half_life);
            if next < EPSILON { 0.0 } else { next }
        };
        self.joy = decay(self.joy, HALF_LIFE_JOY_SEC);
        self.fear = decay(self.fear, HALF_LIFE_FEAR_SEC * fear_mult);
        self.anger = decay(self.anger, HALF_LIFE_ANGER_SEC);
    }

    /// 供遥测展示的简短中文主导情绪标签。
    pub fn label(&self) -> &'static str {
        let a = self.sanitized();
        if a.joy.max(a.fear).max(a.anger) < 0.08 {
            return "平静";
        }
        if a.fear >= 0.35 && a.anger >= 0.35 {
            return "惊怒";
        }
        if a.fear >= a.joy && a.fear >= a.anger {
            "惊恐"
        } else if a.anger >= a.joy {
            "愤怒"
        } else {
            "开心"
        }
    }
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_calm_and_fear_anger_coexist() {
        let mut a = Affect::default();
        assert_eq!(a.label(), "平静");
        a.apply_impulse(AffectChannel::Fear, 0.9);
        a.apply_impulse(AffectChannel::Anger, 0.85);
        assert_eq!(a.fear, 0.9);
        assert_eq!(a.anger, 0.85);
        assert_eq!(a.joy, 0.0);
        assert_eq!(a.label(), "惊怒");
    }

    #[test]
    fn joy_and_negative_peak_cancel_mutually() {
        let mut a = Affect::default();
        a.apply_impulse(AffectChannel::Joy, 0.8);
        a.apply_impulse(AffectChannel::Fear, 0.5);
        assert!((a.fear - 0.5).abs() < 1e-6);
        assert!((a.joy - 0.5).abs() < 1e-6);
        assert!(a.joy + a.fear.max(a.anger) <= 1.0 + 1e-6);

        // 同时存在惊恐与愤怒时，强开心按比例压低两者。
        let mut b = Affect {
            joy: 0.0,
            fear: 0.8,
            anger: 0.4,
        };
        b.apply_impulse(AffectChannel::Joy, 0.6);
        assert!((b.joy - 0.6).abs() < 1e-6);
        assert!((b.fear - 0.4).abs() < 1e-6);
        assert!((b.anger - 0.2).abs() < 1e-6);
    }

    #[test]
    fn tick_decays_exponentially_and_sanitizes_non_finite() {
        let mut a = Affect {
            joy: f32::NAN,
            fear: f32::INFINITY,
            anger: 0.8,
        };
        a.apply_impulse(AffectChannel::Joy, f32::NAN);
        a.tick(60_000);
        assert_eq!(a.joy, 0.0);
        assert_eq!(a.fear, 0.0);
        assert!((a.anger - 0.4).abs() < 1e-4);
        a.tick(3_600_000);
        assert_eq!(a, Affect::default());
    }

    #[test]
    fn modulated_impulse_and_fear_half_life_follow_traits() {
        let bold_soft = crate::stats::AffectModulation::from_traits(100.0, 100.0);
        let timid_tough = crate::stats::AffectModulation::from_traits(0.0, 0.0);

        let mut a = Affect::default();
        let mut b = Affect::default();
        a.apply_modulated_impulse(AffectChannel::Fear, 0.5, bold_soft);
        b.apply_modulated_impulse(AffectChannel::Fear, 0.5, timid_tough);
        assert!(a.fear < b.fear);

        // 胆大猫惊恐半衰期更短，衰减更快。
        let mut fa = Affect {
            fear: 0.8,
            ..Default::default()
        };
        let mut fb = Affect {
            fear: 0.8,
            ..Default::default()
        };
        fa.tick_modulated(45_000, bold_soft);
        fb.tick_modulated(45_000, timid_tough);
        assert!(fa.fear < fb.fear);

        // 软萌猫 Joy 脉冲更强、Anger 脉冲更弱，且守恒三角不等式。
        let mut ja = Affect::default();
        let mut jb = Affect::default();
        ja.apply_modulated_impulse(AffectChannel::Joy, 0.5, bold_soft);
        jb.apply_modulated_impulse(AffectChannel::Joy, 0.5, timid_tough);
        assert!(ja.joy > jb.joy);
        ja.apply_modulated_impulse(AffectChannel::Anger, 0.8, bold_soft);
        assert!(ja.joy + ja.fear.max(ja.anger) <= 1.0 + 1e-6);
    }
}
