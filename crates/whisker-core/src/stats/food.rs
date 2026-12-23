//! 食物营养画像表（`FoodSpec`）与先天口味偏置（`TasteProfile`），统一采用真实千卡量纲并预留 Phase 3 营养成分槽位。

use std::collections::BTreeMap;

use super::profile::splitmix64;

/// 稳定英文 `snake_case` 食物标识，天然兼容多语言与未来自定义/mod 食物扩展。
pub type FoodId = String;

pub const FOOD_ID_MEAL: &str = "meal";
pub const FOOD_ID_WATER: &str = "water";
pub const FOOD_ID_TREAT_FISH: &str = "treat_fish";
pub const FOOD_ID_TREAT_TUBE: &str = "treat_tube";

/// 先天口味偏置值域下限。
pub const TASTE_MIN: f32 = 0.85;
/// 先天口味偏置值域上限。
pub const TASTE_MAX: f32 = 1.15;

/// 内建四种基础食物类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FoodKind {
    /// 主食（`Eat`）。
    Meal,
    /// 清水（`Drink`）。
    Water,
    /// 小鱼干零食。
    TreatFish,
    /// 猫条零食。
    TreatTube,
}

pub const FOOD_KINDS: [FoodKind; 4] = [
    FoodKind::Meal,
    FoodKind::Water,
    FoodKind::TreatFish,
    FoodKind::TreatTube,
];

impl FoodKind {
    /// 稳定英文 `snake_case` ID。
    pub const fn id(self) -> &'static str {
        match self {
            FoodKind::Meal => FOOD_ID_MEAL,
            FoodKind::Water => FOOD_ID_WATER,
            FoodKind::TreatFish => FOOD_ID_TREAT_FISH,
            FoodKind::TreatTube => FOOD_ID_TREAT_TUBE,
        }
    }

    /// 面向界面的中文名。
    pub const fn label(self) -> &'static str {
        match self {
            FoodKind::Meal => "主食",
            FoodKind::Water => "清水",
            FoodKind::TreatFish => "小鱼干",
            FoodKind::TreatTube => "猫条",
        }
    }

    /// 按稳定英文 ID 或中文标签解析食物类别。
    pub fn parse(raw: &str) -> Option<Self> {
        let key = raw.trim();
        let lower = key.to_ascii_lowercase();
        FOOD_KINDS
            .into_iter()
            .find(|k| k.id() == lower || k.label() == key)
    }

    /// 返回该食物的静态营养画像规格。
    pub const fn spec(self) -> FoodSpec {
        match self {
            FoodKind::Meal => FOOD_SPECS[0],
            FoodKind::Water => FOOD_SPECS[1],
            FoodKind::TreatFish => FOOD_SPECS[2],
            FoodKind::TreatTube => FOOD_SPECS[3],
        }
    }
}

/// 食物营养与适口性画像规格（以真实千卡 `kcal` 为内部量纲）。
/// Phase 3 营养成分槽位（`protein_g` / `fat_g` / `carb_g` / `water_ml` / `sodium_mg`）默认 `0.0`，
/// 供后续多底物代谢求解器无缝启用而无需重构。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodSpec {
    pub kind: FoodKind,
    pub id: &'static str,
    /// 热量（kcal）。
    pub kcal: f32,
    /// 胃充盈增量（0.0..=1.0）。
    pub fullness: f32,
    /// 基础适口性（0.0..=1.0）。
    pub palatability: f32,
    /// 单次进食产生的犯腻增量（主食与清水为 0.0）。
    pub satiation: f32,
    /// 口渴变化量（正值微渴，负值补水）。
    pub thirst: f32,
    /// 正常/饥饿状态下的健康微调。
    pub health: f32,
    /// 偏饱/微撑状态下的健康微调（主食微撑 `-0.3`，其余与 `health` 一致）。
    pub health_overfull: f32,
    /// Phase 3 预留：蛋白质（克，默认 0.0）。
    pub protein_g: f32,
    /// Phase 3 预留：脂肪（克，默认 0.0）。
    pub fat_g: f32,
    /// Phase 3 预留：碳水化合物（克，默认 0.0）。
    pub carb_g: f32,
    /// Phase 3 预留：含水量（毫升，默认 0.0）。
    pub water_ml: f32,
    /// Phase 3 预留：钠含量（毫克，默认 0.0）。
    pub sodium_mg: f32,
}

impl Default for FoodSpec {
    fn default() -> Self {
        FOOD_SPECS[0]
    }
}

impl FoodSpec {
    /// 按是否微撑返回对应的健康微调值。
    pub const fn health_delta(self, overfull: bool) -> f32 {
        if overfull {
            self.health_overfull
        } else {
            self.health
        }
    }
}

/// 内建 4 种食物营养画像表，顺序与 `FOOD_KINDS` 一一对应。
pub const FOOD_SPECS: [FoodSpec; 4] = [
    FoodSpec {
        kind: FoodKind::Meal,
        id: FOOD_ID_MEAL,
        kcal: 110.0,
        fullness: 0.55,
        palatability: 0.55,
        satiation: 0.00,
        thirst: 3.0,
        health: 1.0,
        health_overfull: -0.3,
        protein_g: 0.0,
        fat_g: 0.0,
        carb_g: 0.0,
        water_ml: 0.0,
        sodium_mg: 0.0,
    },
    FoodSpec {
        kind: FoodKind::Water,
        id: FOOD_ID_WATER,
        kcal: 0.0,
        fullness: 0.10,
        palatability: 0.40,
        satiation: 0.00,
        thirst: -55.0,
        health: 1.0,
        health_overfull: 1.0,
        protein_g: 0.0,
        fat_g: 0.0,
        carb_g: 0.0,
        water_ml: 0.0,
        sodium_mg: 0.0,
    },
    FoodSpec {
        kind: FoodKind::TreatFish,
        id: FOOD_ID_TREAT_FISH,
        kcal: 38.0,
        fullness: 0.16,
        palatability: 0.85,
        satiation: 0.35,
        thirst: 4.0,
        health: -0.2,
        health_overfull: -0.2,
        protein_g: 0.0,
        fat_g: 0.0,
        carb_g: 0.0,
        water_ml: 0.0,
        sodium_mg: 0.0,
    },
    FoodSpec {
        kind: FoodKind::TreatTube,
        id: FOOD_ID_TREAT_TUBE,
        kcal: 32.0,
        fullness: 0.14,
        palatability: 0.95,
        satiation: 0.32,
        thirst: -8.0,
        health: -0.3,
        health_overfull: -0.3,
        protein_g: 0.0,
        fat_g: 0.0,
        carb_g: 0.0,
        water_ml: 0.0,
        sodium_mg: 0.0,
    },
];

/// 按稳定英文 `FoodId` 查找内建食物规格。
pub fn food_spec_by_id(id: &str) -> Option<FoodSpec> {
    FoodKind::parse(id).map(FoodKind::spec)
}

fn sanitize_taste_value(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(TASTE_MIN, TASTE_MAX)
    } else {
        1.0
    }
}

/// 先天口味偏置映射：`FoodId -> [0.85, 1.15]`，直接乘在适口性与情绪收益上。
#[derive(Debug, Clone, PartialEq)]
pub struct TasteProfile(pub BTreeMap<FoodId, f32>);

impl Default for TasteProfile {
    fn default() -> Self {
        let mut map = BTreeMap::new();
        for kind in FOOD_KINDS {
            map.insert(kind.id().to_string(), 1.0);
        }
        Self(map)
    }
}

impl TasteProfile {
    /// 由实例种子确定性生成 4 种内建食物的先天口味偏置（值域 `[0.85, 1.15]`）。
    pub fn from_seed(seed: u64) -> Self {
        let mut s = seed ^ 0x6A09_E667_F3BC_C908;
        let mut map = BTreeMap::new();
        for kind in FOOD_KINDS {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = splitmix64(s);
            let raw = TASTE_MIN + ((z & 0xFFFF) as f32 / 65535.0) * (TASTE_MAX - TASTE_MIN);
            let rounded = ((raw * 100.0).round() / 100.0).clamp(TASTE_MIN, TASTE_MAX);
            map.insert(kind.id().to_string(), rounded);
        }
        Self(map)
    }

    /// 读取指定 `FoodId` 的口味偏置倍率；缺失或非有限时安全回落为 `1.0`。
    pub fn factor(&self, food_id: &str) -> f32 {
        self.0
            .get(food_id)
            .copied()
            .map_or(1.0, sanitize_taste_value)
    }

    /// 读取内建食物类别的口味偏置倍率。
    pub fn factor_for(&self, kind: FoodKind) -> f32 {
        self.factor(kind.id())
    }

    /// 清洗非法键与越界/非有限倍率，全部钳位回 `[0.85, 1.15]`。
    pub fn sanitize(&mut self) {
        self.0.retain(|k, _| !k.trim().is_empty());
        for value in self.0.values_mut() {
            *value = sanitize_taste_value(*value);
        }
    }

    /// 为旧存档缺失的内建食物键无损回填种子默认值，不覆盖已有键。
    pub fn fill_missing_from(&mut self, fallback: &TasteProfile) {
        for kind in FOOD_KINDS {
            let key = kind.id();
            if !self.0.contains_key(key) {
                self.0.insert(key.to_string(), fallback.factor(key));
            }
        }
        self.sanitize();
    }
}
