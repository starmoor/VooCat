//! 猫的先天底色、品种、年龄与动态活泼度计算（无寿命死亡）。
//! 活泼度由轻度先天底色 `temperament`、年龄曲线、肥胖度及疲劳/健康/肌肉量实时计算，慵懒度为其补数。

use super::{Needs, clamp};

/// 允许的最小与最大档案年龄（月）；仅作成长曲线，不触发寿命死亡。
pub const MIN_AGE_MONTHS: f32 = 2.0;
pub const MAX_AGE_MONTHS: f32 = 360.0;
/// 默认新猫年龄：12 个月（1 岁）。
pub const DEFAULT_AGE_MONTHS: f32 = 12.0;
/// 一个平均公历月对应的毫秒数（30.4375 天）。
const MS_PER_MONTH: f64 = 30.4375 * 86_400_000.0;
/// 单次老化推进上限（1 年），与 `Stats::advance` 一致。
const MAX_AGE_STEP_MS: u64 = 366 * 86_400_000;

/// 常见猫咪品种，用于档案展示与开箱「猫星寄出便签」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Breed {
    #[default]
    OrangeTabby,
    CowCat,
    Calico,
    DragonLi,
    BritishShorthair,
    Ragdoll,
    Siamese,
    AmericanShorthair,
}

pub const BREEDS: [Breed; 8] = [
    Breed::OrangeTabby,
    Breed::CowCat,
    Breed::Calico,
    Breed::DragonLi,
    Breed::BritishShorthair,
    Breed::Ragdoll,
    Breed::Siamese,
    Breed::AmericanShorthair,
];

impl Breed {
    pub const fn as_str(self) -> &'static str {
        match self {
            Breed::OrangeTabby => "orange_tabby",
            Breed::CowCat => "cow_cat",
            Breed::Calico => "calico",
            Breed::DragonLi => "dragon_li",
            Breed::BritishShorthair => "british_shorthair",
            Breed::Ragdoll => "ragdoll",
            Breed::Siamese => "siamese",
            Breed::AmericanShorthair => "american_shorthair",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Breed::OrangeTabby => "中华田园橘猫",
            Breed::CowCat => "奶牛猫",
            Breed::Calico => "三花猫",
            Breed::DragonLi => "狸花猫",
            Breed::BritishShorthair => "英短蓝猫",
            Breed::Ragdoll => "布偶猫",
            Breed::Siamese => "暹罗猫",
            Breed::AmericanShorthair => "美短虎斑",
        }
    }

    /// 供包裹小便签等窄区域展示的简短品种名。
    pub const fn short_label(self) -> &'static str {
        match self {
            Breed::OrangeTabby => "橘猫",
            Breed::CowCat => "奶牛猫",
            Breed::Calico => "三花猫",
            Breed::DragonLi => "狸花猫",
            Breed::BritishShorthair => "英短",
            Breed::Ragdoll => "布偶猫",
            Breed::Siamese => "暹罗猫",
            Breed::AmericanShorthair => "美短",
        }
    }

    pub fn from_seed(seed: u64) -> Self {
        let mixed = splitmix64(seed ^ 0x517C_C1B7_2722_0A95);
        BREEDS[(mixed as usize) % BREEDS.len()]
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let key = raw.trim();
        let lower = key.to_ascii_lowercase();
        BREEDS
            .into_iter()
            .find(|b| b.as_str() == lower || b.label() == key || b.short_label() == key)
    }
}

/// 从实例种子确定性地生成初始年龄（4 个月到 72 个月，整月）。
pub fn age_from_seed(seed: u64) -> f32 {
    let mixed = splitmix64(seed ^ 0xD6E8_FEB8_6659_FD93);
    let months = 4 + (mixed % 69) as u32;
    months as f32
}

/// 将年龄收进合法区间 `[MIN_AGE_MONTHS, MAX_AGE_MONTHS]`。
pub fn sanitize_age(age_months: f32) -> f32 {
    if age_months.is_finite() {
        age_months.clamp(MIN_AGE_MONTHS, MAX_AGE_MONTHS)
    } else {
        DEFAULT_AGE_MONTHS
    }
}

/// 随真实时间推进年龄（无寿命死亡，上限 `MAX_AGE_MONTHS`）。
pub fn advance_age(age_months: f32, elapsed_ms: u64) -> f32 {
    let cur = sanitize_age(age_months);
    if elapsed_ms == 0 {
        return cur;
    }
    let delta = elapsed_ms.min(MAX_AGE_STEP_MS) as f64 / MS_PER_MONTH;
    sanitize_age((f64::from(cur) + delta) as f32)
}

/// 把月龄格式化为简短中文（如「6个月」「2岁」「1岁半」）。
pub fn format_age(age_months: f32) -> String {
    let total = sanitize_age(age_months).round() as u32;
    if total < 12 {
        return format!("{total}个月");
    }
    let years = total / 12;
    let rem = total % 12;
    if rem == 0 {
        format!("{years}岁")
    } else if rem == 6 {
        format!("{years}岁半")
    } else {
        format!("{years}岁{rem}个月")
    }
}

/// 猫的性格维度，各在 0 到 100 之间，由实例种子稳定生成并随档案持久化。
/// 不再保存静态对立的 `chill` 字段，实际活泼度与慵懒度由 `effective_lively` 动态计算。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Personality {
    /// 轻度先天活泼底色（0..=100，默认 50）。
    pub temperament: f32,
    /// 粘人度：喜欢贴近主人、蹭人。
    pub affectionate: f32,
    /// 好奇心：容易被新窗口与同伴吸引。
    pub curious: f32,
}

impl Default for Personality {
    fn default() -> Self {
        Personality {
            temperament: 50.0,
            affectionate: 60.0,
            curious: 55.0,
        }
    }
}

impl Personality {
    /// 从实例种子确定性地生成一套性格；`temperament` 收在较温和的 `[30, 75]`，留给年龄与体型主导空间。
    pub fn from_seed(seed: u64) -> Personality {
        let mut s = seed ^ 0xA076_1D64_78BD_642F;
        let mut next = |lo: f32, span: f32| {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = splitmix64(s);
            let raw = lo + ((z & 0xFFFF) as f32 / 65535.0) * span;
            (raw * 10.0).round() / 10.0
        };
        Personality {
            temperament: next(30.0, 45.0),
            affectionate: next(25.0, 65.0),
            curious: next(25.0, 65.0),
        }
    }

    pub fn sanitized(self) -> Personality {
        Personality {
            temperament: clamp(self.temperament),
            affectionate: clamp(self.affectionate),
            curious: clamp(self.curious),
        }
    }

    /// 实时有效活泼度（`3.0..=100.0`，不因过胖锁死为 0）。
    pub fn effective_lively(&self, needs: &Needs, age_months: f32) -> f32 {
        let p = self.sanitized();
        let base = 50.0 + (p.temperament - 50.0) * 0.55;
        let age_delta = age_lively_offset(sanitize_age(age_months));

        let weight = clamp(needs.weight);
        let fat_delta = if weight > 30.0 {
            let ratio = (weight - 30.0) / 70.0;
            -34.0 * ratio.powf(1.25)
        } else if weight < 25.0 {
            ((25.0 - weight) / 25.0) * 4.0
        } else {
            0.0
        };

        let fatigue = clamp(needs.fatigue);
        let fatigue_delta = -((fatigue - 25.0).max(0.0) / 75.0) * 28.0;

        let health = clamp(needs.health);
        let health_delta = -((75.0 - health).max(0.0) / 75.0) * 26.0;

        let muscle = clamp(needs.muscle);
        let muscle_delta = ((muscle - 35.0) / 65.0) * 10.0;

        (base + age_delta + fat_delta + fatigue_delta + health_delta + muscle_delta)
            .clamp(3.0, 100.0)
    }

    /// 实时有效慵懒度，恒为 `effective_lively` 对 100 的补数。
    pub fn effective_lazy(&self, needs: &Needs, age_months: f32) -> f32 {
        (100.0 - self.effective_lively(needs, age_months)).clamp(0.0, 100.0)
    }

    /// 按当前动态活泼/慵懒与粘人/好奇给出中文性格标签。
    pub fn label(&self, needs: &Needs, age_months: f32) -> &'static str {
        let p = self.sanitized();
        let lively = p.effective_lively(needs, age_months);
        let lazy = 100.0 - lively;
        let traits = [(lively, 0), (p.affectionate, 1), (p.curious, 2), (lazy, 3)];
        let dominant = traits
            .into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, idx)| idx)
            .unwrap_or(0);
        match dominant {
            0 if p.curious >= 70.0 => "机灵顽皮",
            0 => "活泼好动",
            1 => "软萌粘人",
            2 => "好奇探索",
            _ => "佛系慵懒",
        }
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

fn splitmix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
