//! 实例基因系数（`Genes`）与七维数值快照（`Needs`）定义。

use super::{Stat, clamp};

/// 每个实例的基因，缩放对应变量的变化速度。1 是普通。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Genes {
    pub appetite: f32,
    pub hydration: f32,
    pub energy: f32,
    pub metabolism: f32,
    pub cheer: f32,
    pub vitality: f32,
    pub physique: f32,
}

impl Default for Genes {
    fn default() -> Self {
        Genes {
            appetite: 1.0,
            hydration: 1.0,
            energy: 1.0,
            metabolism: 1.0,
            cheer: 1.0,
            vitality: 1.0,
            physique: 1.0,
        }
    }
}

impl Genes {
    pub(super) fn scale_for(self, stat: Stat) -> f32 {
        let raw = match stat {
            Stat::Hunger => self.appetite,
            Stat::Thirst => self.hydration,
            Stat::Fatigue => self.energy,
            Stat::Weight => self.metabolism,
            Stat::Happiness => self.cheer,
            Stat::Health => self.vitality,
            Stat::Muscle => self.physique,
        };
        if raw.is_finite() { raw.max(0.0) } else { 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Needs {
    pub hunger: f32,
    pub thirst: f32,
    pub fatigue: f32,
    pub weight: f32,
    pub happiness: f32,
    pub health: f32,
    pub muscle: f32,
}

impl Default for Needs {
    fn default() -> Self {
        Needs {
            hunger: 30.0,
            thirst: 25.0,
            fatigue: 20.0,
            weight: 30.0,
            happiness: 70.0,
            health: 85.0,
            muscle: 35.0,
        }
    }
}

impl Needs {
    /// 由肥胖值与肌肉量换算出的体重，单位千克。默认状态下约 4.5 kg。
    pub fn body_weight_kg(&self) -> f32 {
        let fat = clamp(self.weight);
        let mus = clamp(self.muscle);
        2.6 + fat * 0.042 + mus * 0.018
    }
}
