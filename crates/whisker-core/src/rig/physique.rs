//! 年龄成长外观与体型视觉缩放因子：由档案月龄 `age_months` 与肥胖值 `weight` 派生克制的骨骼/渲染比例。
//! 默认成年标准体型（12 月龄、weight=30）严格恒等，确保既有视觉基线零变动。

use crate::stats::sanitize_age;

/// 正常体型参考肥胖值（与 `Stats` 默认初始 `Weight = 30.0` 对齐）。
pub const DEFAULT_WEIGHT: f32 = 30.0;

/// 猫的年龄成长与体型视觉比例因子（保持 `Copy`，随 `RigPose` 传递）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physique {
    /// 整体缩放（以脚底地面 `y = 150` 为锚点）：幼猫紧凑偏小、成年 1.0、老年微收。
    pub body_scale: f32,
    /// 头部相对缩放：幼猫头身比略大，成年 1.0，老年微收。
    pub head_scale: f32,
    /// 眼睛相对缩放：幼猫眼大圆润，成年 1.0，老年略微沉静收敛。
    pub eye_scale: f32,
    /// 双耳相对缩放：幼猫耳尖更显灵动偏大，成年/老年 1.0。
    pub ear_scale: f32,
    /// 躯干横向圆润倍率：偏瘦 < 1.0，标准 1.0，偏胖 > 1.0。
    pub torso_width: f32,
    /// 腹部额外饱满下垂量（逻辑像素）：偏瘦为负，标准 0.0，偏胖为正。
    pub belly_plump: f32,
    /// 两颊丰满度增量（逻辑像素）：偏胖橘猫腮帮更圆润，标准 0.0。
    pub cheek_chub: f32,
    /// 老年猫眉吻银霜强度（`0.0..=1.0`；9 岁以下恒为 `0.0`）。
    pub senior_silver: f32,
}

impl Physique {
    /// 严格恒等比例（成年标准体型）。
    pub const IDENTITY: Self = Self {
        body_scale: 1.0,
        head_scale: 1.0,
        eye_scale: 1.0,
        ear_scale: 1.0,
        torso_width: 1.0,
        belly_plump: 0.0,
        cheek_chub: 0.0,
        senior_silver: 0.0,
    };

    /// 按档案月龄与肥胖值派生视觉比例因子。
    pub fn from_profile(age_months: f32, weight: f32) -> Self {
        let age = sanitize_age(age_months);
        let w = if weight.is_finite() {
            weight.clamp(0.0, 100.0)
        } else {
            DEFAULT_WEIGHT
        };

        let (body_scale, head_scale, eye_scale, ear_scale, senior_silver) = if age < 10.0 {
            let ks = smoothstep((10.0 - age) / 8.0);
            (
                1.0 - 0.16 * ks,
                1.0 + 0.12 * ks,
                1.0 + 0.11 * ks,
                1.0 + 0.10 * ks,
                0.0,
            )
        } else if age > 108.0 {
            let ss = smoothstep((age - 108.0) / 132.0);
            (1.0 - 0.045 * ss, 1.0 - 0.02 * ss, 1.0 - 0.06 * ss, 1.0, ss)
        } else {
            (1.0, 1.0, 1.0, 1.0, 0.0)
        };

        let (torso_width, belly_plump, cheek_chub) = if w < 25.0 {
            let sl = ((25.0 - w) / 25.0).clamp(0.0, 1.0);
            (1.0 - 0.10 * sl, -4.0 * sl, -1.2 * sl)
        } else if w > 38.0 {
            let cs = smoothstep((w - 38.0) / 62.0);
            (1.0 + 0.18 * cs, 9.5 * cs, 3.2 * cs)
        } else {
            (1.0, 0.0, 0.0)
        };

        Self {
            body_scale,
            head_scale,
            eye_scale,
            ear_scale,
            torso_width,
            belly_plump,
            cheek_chub,
            senior_silver,
        }
        .sanitized()
    }

    /// 是否处于默认成年标准体型（与 `IDENTITY` 完全一致，走零开销原渲染路径）。
    pub fn is_identity(self) -> bool {
        (self.body_scale - 1.0).abs() < 1e-5
            && (self.head_scale - 1.0).abs() < 1e-5
            && (self.eye_scale - 1.0).abs() < 1e-5
            && (self.ear_scale - 1.0).abs() < 1e-5
            && (self.torso_width - 1.0).abs() < 1e-5
            && self.belly_plump.abs() < 1e-5
            && self.cheek_chub.abs() < 1e-5
            && self.senior_silver.abs() < 1e-5
    }

    /// 收敛非法或越界浮点值，防止渲染路径溢出 192×192 画布。
    pub fn sanitized(self) -> Self {
        let fix = |v: f32, def: f32, lo: f32, hi: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { def }
        };
        Self {
            body_scale: fix(self.body_scale, 1.0, 0.78, 1.08),
            head_scale: fix(self.head_scale, 1.0, 0.90, 1.18),
            eye_scale: fix(self.eye_scale, 1.0, 0.85, 1.18),
            ear_scale: fix(self.ear_scale, 1.0, 0.90, 1.15),
            torso_width: fix(self.torso_width, 1.0, 0.86, 1.22),
            belly_plump: fix(self.belly_plump, 0.0, -5.0, 11.0),
            cheek_chub: fix(self.cheek_chub, 0.0, -2.0, 4.0),
            senior_silver: fix(self.senior_silver, 0.0, 0.0, 1.0),
        }
    }
}

impl Default for Physique {
    fn default() -> Self {
        Self::IDENTITY
    }
}

fn smoothstep(raw: f32) -> f32 {
    let t = raw.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::DEFAULT_AGE_MONTHS;

    #[test]
    fn default_adult_normal_weight_is_exact_identity() {
        let p = Physique::from_profile(DEFAULT_AGE_MONTHS, DEFAULT_WEIGHT);
        assert_eq!(p, Physique::IDENTITY);
        assert!(p.is_identity());
    }

    #[test]
    fn kitten_chubby_slim_and_senior_curves_are_monotonic_and_bounded() {
        let kitten = Physique::from_profile(3.0, DEFAULT_WEIGHT);
        assert!(kitten.body_scale < 0.92);
        assert!(kitten.head_scale > 1.05);
        assert!(kitten.eye_scale > 1.05);
        assert!(kitten.ear_scale > 1.04);
        assert_eq!(kitten.senior_silver, 0.0);

        let chubby = Physique::from_profile(24.0, 92.0);
        assert!(chubby.torso_width > 1.12);
        assert!(chubby.belly_plump > 6.0);
        assert!(chubby.cheek_chub > 2.0);

        let slim = Physique::from_profile(24.0, 5.0);
        assert!(slim.torso_width < 0.95);
        assert!(slim.belly_plump < -2.0);

        let senior = Physique::from_profile(180.0, DEFAULT_WEIGHT);
        assert!(senior.body_scale < 1.0);
        assert!(senior.eye_scale < 1.0);
        assert!(senior.senior_silver > 0.4);

        let nan_safe = Physique::from_profile(f32::NAN, f32::INFINITY);
        assert_eq!(nan_safe, Physique::IDENTITY);
    }
}
