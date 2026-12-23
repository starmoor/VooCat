//! 实例基因系数（`Genes`）与七维数值快照（`Needs`）定义。

use super::{Breed, CatProfile, Sex, Stat, clamp, profile::splitmix64};

/// 代谢基因合法值域下限（约 -15%）。
pub const GENE_METABOLISM_MIN: f32 = 0.85;
/// 代谢基因合法值域上限（约 +18%）。
pub const GENE_METABOLISM_MAX: f32 = 1.18;
/// 其余基因系数合法值域下限。
pub const GENE_OTHER_MIN: f32 = 0.88;
/// 其余基因系数合法值域上限。
pub const GENE_OTHER_MAX: f32 = 1.14;

fn sanitize_gene(raw: f32, lo: f32, hi: f32) -> f32 {
    if raw.is_finite() {
        raw.clamp(lo, hi)
    } else {
        1.0
    }
}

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
    /// 由实例种子确定性生成一套收口后的个体基因系数：
    /// `metabolism ∈ [0.85, 1.18]`，其余 6 项系数 `∈ [0.88, 1.14]`。
    pub fn from_seed(seed: u64) -> Self {
        let mut s = seed ^ 0x3C6E_F372_FE94_F82B;
        let mut next = |lo: f32, hi: f32| {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = splitmix64(s);
            let raw = lo + ((z & 0xFFFF) as f32 / 65535.0) * (hi - lo);
            ((raw * 1000.0).round() / 1000.0).clamp(lo, hi)
        };
        Genes {
            appetite: next(GENE_OTHER_MIN, GENE_OTHER_MAX),
            hydration: next(GENE_OTHER_MIN, GENE_OTHER_MAX),
            energy: next(GENE_OTHER_MIN, GENE_OTHER_MAX),
            metabolism: next(GENE_METABOLISM_MIN, GENE_METABOLISM_MAX),
            cheer: next(GENE_OTHER_MIN, GENE_OTHER_MAX),
            vitality: next(GENE_OTHER_MIN, GENE_OTHER_MAX),
            physique: next(GENE_OTHER_MIN, GENE_OTHER_MAX),
        }
    }

    /// 清洗基因系数：非有限值回退 `1.0`，`metabolism` 钳位至 `[0.85, 1.18]`，其余钳位至 `[0.88, 1.14]`。
    pub fn sanitized(self) -> Self {
        Genes {
            appetite: sanitize_gene(self.appetite, GENE_OTHER_MIN, GENE_OTHER_MAX),
            hydration: sanitize_gene(self.hydration, GENE_OTHER_MIN, GENE_OTHER_MAX),
            energy: sanitize_gene(self.energy, GENE_OTHER_MIN, GENE_OTHER_MAX),
            metabolism: sanitize_gene(self.metabolism, GENE_METABOLISM_MIN, GENE_METABOLISM_MAX),
            cheer: sanitize_gene(self.cheer, GENE_OTHER_MIN, GENE_OTHER_MAX),
            vitality: sanitize_gene(self.vitality, GENE_OTHER_MIN, GENE_OTHER_MAX),
            physique: sanitize_gene(self.physique, GENE_OTHER_MIN, GENE_OTHER_MAX),
        }
    }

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

    /// 按骨架缩放系数与性别骨架系数派生的体重（千克）；当 `frame_scale * sex_frame == 1.0` 时严格等价于 `body_weight_kg`。
    pub fn body_weight_kg_scaled(&self, frame_scale: f32, sex_frame: f32) -> f32 {
        let fs = if frame_scale.is_finite() && frame_scale > 0.0 {
            frame_scale
        } else {
            1.0
        };
        let sf = if sex_frame.is_finite() && sex_frame > 0.0 {
            sex_frame
        } else {
            1.0
        };
        fs * sf * self.body_weight_kg()
    }

    /// 按品种与性别骨架缩放派生的体重（千克）。
    pub fn body_weight_kg_for(&self, breed: Breed, sex: Sex) -> f32 {
        self.body_weight_kg_scaled(breed.frame_scale(), sex.sex_frame())
    }

    /// 按个体档案（品种与性别骨架缩放）派生的体重（千克）。
    pub fn body_weight_kg_for_profile(&self, profile: &CatProfile) -> f32 {
        self.body_weight_kg_for(profile.breed, profile.sex)
    }
}
