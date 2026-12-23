//! 生物共振 Phase 1 调参常量表与纯内存运行时调参结构体（永不落盘，支持合法化清洗与预设档位）。

/// 默认桌宠节奏倍率（L1 慢速养成加速 5 倍，L2/L3 恒定 1.0× 现实时间）。
pub const DEFAULT_GROWTH_PACE: f32 = 5.0;
/// 写实档节奏倍率（1.0×）。
pub const REALISTIC_GROWTH_PACE: f32 = 1.0;
/// 温和档节奏倍率（2.5×）。
pub const GENTLE_GROWTH_PACE: f32 = 2.5;
/// 节奏倍率合法闭区间（兼容调试面板 20.0× 快进验证）。
pub const MIN_GROWTH_PACE: f32 = 0.25;
pub const MAX_GROWTH_PACE: f32 = 25.0;

/// 1.0× 写实档基准囤脂汇率（kcal / +1.0 body_fat）。
pub const BASE_KCAL_PER_FAT_GAIN: f32 = 90.0;
/// 1.0× 写实档基准燃脂汇率（kcal / -1.0 body_fat，非对称 0.75× 效率）。
pub const BASE_KCAL_PER_FAT_BURN: f32 = 120.0;
/// 1.0× 写实档基准增肌汇率（kcal / +1.0 muscle）。
pub const BASE_KCAL_PER_MUSCLE_GAIN: f32 = 60.0;

/// 糖原缓冲死区默认宽度（±25.0 kcal 内不发生体脂转化）。
pub const DEFAULT_ENERGY_DEADBAND_KCAL: f32 = 25.0;
/// 能量结余池绝对值钳位上限（±300.0 kcal）。
pub const DEFAULT_ENERGY_BALANCE_LIMIT_KCAL: f32 = 300.0;
/// 每小时溢出热量转化比例（6%/h，半衰期约 11h）。
pub const DEFAULT_CONVERSION_FRACTION_PER_HOUR: f32 = 0.06;
/// 触发运动增肌分流的当日活跃消耗门槛（kcal）。
pub const DEFAULT_ACTIVE_MUSCLE_THRESHOLD_KCAL: f32 = 25.0;
/// 达标时盈余热量优先分流至肌肉的比例（25%）。
pub const DEFAULT_MUSCLE_DIVERSION_RATIO: f32 = 0.25;
/// 低于该体脂阈值时，热量赤字按比例折损肌肉并微拖健康。
pub const DEFAULT_LOW_FAT_MUSCLE_THRESHOLD: f32 = 15.0;
/// 低体脂赤字下折损肌肉的能量分担比例（50%）。
pub const DEFAULT_LOW_FAT_MUSCLE_LOSS_RATIO: f32 = 0.50;

/// 标准成年猫静息每小时基础代谢系数（kcal/h）。
pub const DEFAULT_BMR_BASE_KCAL_PER_HOUR: f32 = 8.6;
/// 计步器联动：每累计 100 猫步的额外消耗（kcal）。
pub const DEFAULT_KCAL_PER_100_STEPS: f32 = 0.8;

/// 主食胃满拒吃阈值（`stomach_fullness >= 0.80` 拒食）。
pub const DEFAULT_MEAL_REFUSE_FULLNESS: f32 = 0.80;
/// 主食半饱减半进食阈值（`0.55 <= stomach_fullness < 0.80`）。
pub const DEFAULT_MEAL_PARTIAL_FULLNESS: f32 = 0.55;
/// 主食不饿拒吃阈值（`hunger < 12.0` 拒食）。
pub const DEFAULT_MEAL_REFUSE_HUNGER: f32 = 12.0;
/// 清水极满暂缓阈值（`stomach_fullness >= 0.95`）。
pub const DEFAULT_WATER_REFUSE_FULLNESS: f32 = 0.95;
/// 零食胃满拒吃阈值（`stomach_fullness >= 0.94`）。
pub const DEFAULT_TREAT_REFUSE_FULLNESS: f32 = 0.94;
/// 零食犯腻拒吃阈值（`treat_satiation >= 0.92`）。
pub const DEFAULT_TREAT_REFUSE_SATIATION: f32 = 0.92;
/// 零食犯腻对情绪收益的幂函数衰减指数。
pub const DEFAULT_TREAT_JOY_EXPONENT: f32 = 1.6;
/// 清醒期胃充盈线性排空速率（每小时）。
pub const DEFAULT_STOMACH_DRAIN_AWAKE_PER_HOUR: f32 = 0.24;
/// 睡眠期胃充盈线性排空速率（每小时）。
pub const DEFAULT_STOMACH_DRAIN_SLEEP_PER_HOUR: f32 = 0.18;
/// 零食犯腻度自然回落速率（每小时）。
pub const DEFAULT_TREAT_SATIATION_DECAY_PER_HOUR: f32 = 0.22;
/// 进食瞬间的即刻饱腹安抚比例（35%，其余 65% 随消化流出缓解饥饿）。
pub const DEFAULT_IMMEDIATE_HUNGER_RELIEF_RATIO: f32 = 0.35;

/// 社交电量进入过刺激疲劳态的迟滞下阈（`<= 0.20`）。
pub const DEFAULT_SOCIAL_ENTER_FATIGUE: f32 = 0.20;
/// 社交电量解除过刺激疲劳态的迟滞上阈（`>= 0.55`）。
pub const DEFAULT_SOCIAL_EXIT_FATIGUE: f32 = 0.55;
/// 舒适区连抚基础耗电速率（每秒）。
pub const DEFAULT_SOCIAL_PET_DRAIN_PER_SEC: f32 = 0.025;
/// 高频逗猫单次互动耗电。
pub const DEFAULT_SOCIAL_PLAY_COST: f32 = 0.06;
/// 无接触静置每分钟社交电量恢复量。
pub const DEFAULT_SOCIAL_RECOVER_PER_MIN: f32 = 0.15;
/// 睡眠期社交电量恢复倍率（双倍）。
pub const DEFAULT_SOCIAL_SLEEP_RECOVER_MULT: f32 = 2.0;

/// 面向设置的离散养成节奏档位（仅缩放 L1 慢速转化层，不改变 L2/L3 现实时间节律）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GrowthPace {
    /// 写实档（`1.0×`）。
    Slow,
    /// 温和档（`2.5×`）。
    Gentle,
    /// 桌宠标准收获感档（`5.0×`，默认）。
    #[default]
    Standard,
}

impl GrowthPace {
    /// 全部三档离散节奏列表。
    pub const ALL: [Self; 3] = [Self::Slow, Self::Gentle, Self::Standard];

    /// 返回对应的 L1 节奏倍率。
    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Slow => REALISTIC_GROWTH_PACE,
            Self::Gentle => GENTLE_GROWTH_PACE,
            Self::Standard => DEFAULT_GROWTH_PACE,
        }
    }

    /// 稳定英文 `snake_case` 协议键名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Gentle => "gentle",
            Self::Standard => "standard",
        }
    }

    /// 面向展示层的中文名称。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Slow => "写实慢养（1.0×）",
            Self::Gentle => "温和节奏（2.5×）",
            Self::Standard => "标准桌宠（5.0×）",
        }
    }

    /// 解析英文键名或中文标签。
    pub fn parse(raw: &str) -> Option<Self> {
        let key = raw.trim();
        let lower = key.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == lower || p.label() == key)
    }
}

/// 纯内存生物共振计算参数表（绝不落盘；可通过调试面板临时覆盖并随时重置或清洗）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BioTuning {
    /// L1 慢速养成转化倍率（默认 `5.0`，写实档 `1.0`）。
    pub growth_pace: f32,
    /// 当前节奏下的囤脂汇率（kcal / +1.0 body_fat；5.0× 为 `18.0`，1.0× 为 `90.0`）。
    pub kcal_per_fat_gain: f32,
    /// 当前节奏下的燃脂汇率（kcal / -1.0 body_fat；5.0× 为 `24.0`，1.0× 为 `120.0`）。
    pub kcal_per_fat_burn: f32,
    /// 当前节奏下的增肌汇率（kcal / +1.0 muscle；5.0× 为 `12.0`，1.0× 为 `60.0`）。
    pub kcal_per_muscle_gain: f32,
    /// 能量结余糖原死区宽度（`±25.0 kcal` 内体脂变化严格为 0）。
    pub energy_deadband_kcal: f32,
    /// 能量结余池对称钳位上限（`±300.0 kcal`）。
    pub energy_balance_limit_kcal: f32,
    /// 每小时溢出热量转化比例（`0.06`）。
    pub conversion_fraction_per_hour: f32,
    /// 触发盈余增肌分流的当日活跃运动消耗门槛（`25.0 kcal`）。
    pub active_muscle_threshold_kcal: f32,
    /// 达标时盈余热量分流至肌肉的比例（`0.25`）。
    pub muscle_diversion_ratio: f32,
    /// 低体脂保护线（低于该值时赤字折损肌肉）。
    pub low_fat_muscle_threshold: f32,
    /// 低体脂赤字下肌肉折损能量占比（`0.50`）。
    pub low_fat_muscle_loss_ratio: f32,
    /// 任意连续 24h 内允许的最大增脂幅度（正值；5.0× 为 `7.5`，1.0× 为 `3.5`）。
    pub daily_fat_gain_cap: f32,
    /// 任意连续 24h 内允许的最大减脂幅度（正值；5.0× 为 `5.0`，1.0× 为 `2.5`）。
    pub daily_fat_loss_cap: f32,
    /// 静息基准 BMR 系数（`8.6 kcal/h`）。
    pub bmr_base_kcal_per_hour: f32,
    /// 计步器每 100 猫步额外耗能（`0.8 kcal`）。
    pub kcal_per_100_steps: f32,
    /// 主食胃满拒食阈值（`0.80`）。
    pub meal_refuse_fullness: f32,
    /// 主食半饱减半进食阈值（`0.55`）。
    pub meal_partial_fullness: f32,
    /// 主食不饿拒食阈值（`hunger < 12.0`）。
    pub meal_refuse_hunger: f32,
    /// 清水极满暂缓阈值（`0.95`）。
    pub water_refuse_fullness: f32,
    /// 零食胃满拒吃阈值（`0.94`）。
    pub treat_refuse_fullness: f32,
    /// 零食犯腻拒吃阈值（`0.92`）。
    pub treat_refuse_satiation: f32,
    /// 零食犯腻情绪衰减指数（`1.6`）。
    pub treat_joy_exponent: f32,
    /// 清醒期胃充盈排空速率（`0.24/h`）。
    pub stomach_drain_awake_per_hour: f32,
    /// 睡眠期胃充盈排空速率（`0.18/h`）。
    pub stomach_drain_sleep_per_hour: f32,
    /// 零食犯腻自然回落速率（`0.22/h`）。
    pub treat_satiation_decay_per_hour: f32,
    /// 进食瞬间的即刻饱腹安抚比例（`0.35`）。
    pub immediate_hunger_relief_ratio: f32,
    /// 社交电量进入过刺激疲劳态的阈值（`<= 0.20`）。
    pub social_enter_fatigue: f32,
    /// 社交电量解除过刺激疲劳态的阈值（`>= 0.55`）。
    pub social_exit_fatigue: f32,
    /// 舒适区连抚基础耗电速率（`0.025/s`）。
    pub social_pet_drain_per_sec: f32,
    /// 高频逗猫单次耗电（`0.06`）。
    pub social_play_cost: f32,
    /// 无接触静置每分钟恢复速率（`0.15/min`）。
    pub social_recover_per_min: f32,
    /// 睡眠期社交电量恢复倍率（`2.0×`）。
    pub social_sleep_recover_mult: f32,
    /// 可选的单日信任增量上限手动覆盖（仅内存调试面板使用，`None` 时按 `growth_pace` 派生）。
    pub trust_daily_cap_override: Option<f32>,
}

impl Default for BioTuning {
    fn default() -> Self {
        Self::standard_5x()
    }
}

impl BioTuning {
    /// 默认标准桌宠节奏预设（`5.0×`：囤脂 `18` / 燃脂 `24` / 增肌 `12`，24h 上限 `[-5.0, +7.5]`）。
    pub fn standard_5x() -> Self {
        Self::from_growth_pace(DEFAULT_GROWTH_PACE)
    }

    /// 写实慢养预设（`1.0×`：囤脂 `90` / 燃脂 `120` / 增肌 `60`，24h 上限 `[-2.5, +3.5]`）。
    pub fn realistic_1x() -> Self {
        Self::from_growth_pace(REALISTIC_GROWTH_PACE)
    }

    /// 温和节奏预设（`2.5×`）。
    pub fn gentle_2_5x() -> Self {
        Self::from_growth_pace(GENTLE_GROWTH_PACE)
    }

    /// 由离散节奏枚举构建对应调参表。
    pub fn from_pace(pace: GrowthPace) -> Self {
        Self::from_growth_pace(pace.multiplier())
    }

    /// 由任意正数 `growth_pace` 派生一套合法调参表（自动钳位至 `[0.25, 25.0]`）。
    pub fn from_growth_pace(pace: f32) -> Self {
        let p = sanitize_range(pace, MIN_GROWTH_PACE, MAX_GROWTH_PACE, DEFAULT_GROWTH_PACE);
        let sqrt_p = p.sqrt();
        Self {
            growth_pace: p,
            kcal_per_fat_gain: BASE_KCAL_PER_FAT_GAIN / p,
            kcal_per_fat_burn: BASE_KCAL_PER_FAT_BURN / p,
            kcal_per_muscle_gain: BASE_KCAL_PER_MUSCLE_GAIN / p,
            energy_deadband_kcal: DEFAULT_ENERGY_DEADBAND_KCAL,
            energy_balance_limit_kcal: DEFAULT_ENERGY_BALANCE_LIMIT_KCAL,
            conversion_fraction_per_hour: DEFAULT_CONVERSION_FRACTION_PER_HOUR,
            active_muscle_threshold_kcal: DEFAULT_ACTIVE_MUSCLE_THRESHOLD_KCAL,
            muscle_diversion_ratio: DEFAULT_MUSCLE_DIVERSION_RATIO,
            low_fat_muscle_threshold: DEFAULT_LOW_FAT_MUSCLE_THRESHOLD,
            low_fat_muscle_loss_ratio: DEFAULT_LOW_FAT_MUSCLE_LOSS_RATIO,
            daily_fat_gain_cap: (3.5 * sqrt_p).min(7.5),
            daily_fat_loss_cap: (2.5 * sqrt_p).min(5.0),
            bmr_base_kcal_per_hour: DEFAULT_BMR_BASE_KCAL_PER_HOUR,
            kcal_per_100_steps: DEFAULT_KCAL_PER_100_STEPS,
            meal_refuse_fullness: DEFAULT_MEAL_REFUSE_FULLNESS,
            meal_partial_fullness: DEFAULT_MEAL_PARTIAL_FULLNESS,
            meal_refuse_hunger: DEFAULT_MEAL_REFUSE_HUNGER,
            water_refuse_fullness: DEFAULT_WATER_REFUSE_FULLNESS,
            treat_refuse_fullness: DEFAULT_TREAT_REFUSE_FULLNESS,
            treat_refuse_satiation: DEFAULT_TREAT_REFUSE_SATIATION,
            treat_joy_exponent: DEFAULT_TREAT_JOY_EXPONENT,
            stomach_drain_awake_per_hour: DEFAULT_STOMACH_DRAIN_AWAKE_PER_HOUR,
            stomach_drain_sleep_per_hour: DEFAULT_STOMACH_DRAIN_SLEEP_PER_HOUR,
            treat_satiation_decay_per_hour: DEFAULT_TREAT_SATIATION_DECAY_PER_HOUR,
            immediate_hunger_relief_ratio: DEFAULT_IMMEDIATE_HUNGER_RELIEF_RATIO,
            social_enter_fatigue: DEFAULT_SOCIAL_ENTER_FATIGUE,
            social_exit_fatigue: DEFAULT_SOCIAL_EXIT_FATIGUE,
            social_pet_drain_per_sec: DEFAULT_SOCIAL_PET_DRAIN_PER_SEC,
            social_play_cost: DEFAULT_SOCIAL_PLAY_COST,
            social_recover_per_min: DEFAULT_SOCIAL_RECOVER_PER_MIN,
            social_sleep_recover_mult: DEFAULT_SOCIAL_SLEEP_RECOVER_MULT,
            trust_daily_cap_override: None,
        }
    }

    /// 切换 `growth_pace` 并同步重算所有受节奏缩放的 L1 汇率与 24h 非对称体脂上限。
    pub fn set_growth_pace(&mut self, pace: f32) {
        let p = sanitize_range(pace, MIN_GROWTH_PACE, MAX_GROWTH_PACE, DEFAULT_GROWTH_PACE);
        let sqrt_p = p.sqrt();
        self.growth_pace = p;
        self.kcal_per_fat_gain = BASE_KCAL_PER_FAT_GAIN / p;
        self.kcal_per_fat_burn = BASE_KCAL_PER_FAT_BURN / p;
        self.kcal_per_muscle_gain = BASE_KCAL_PER_MUSCLE_GAIN / p;
        self.daily_fat_gain_cap = (3.5 * sqrt_p).min(7.5);
        self.daily_fat_loss_cap = (2.5 * sqrt_p).min(5.0);
        self.sanitize();
    }

    /// 返回有符号的 24h 体脂变化闭区间 `(min_loss, max_gain)`。
    pub fn daily_fat_delta_bounds(&self) -> (f32, f32) {
        let t = self.sanitized();
        (-t.daily_fat_loss_cap, t.daily_fat_gain_cap)
    }

    /// 清洗全部调参字段：将非有限值回退默认、钳位至安全正区间，防止除零或门控阈值倒挂。
    pub fn sanitize(&mut self) {
        let p = sanitize_range(
            self.growth_pace,
            MIN_GROWTH_PACE,
            MAX_GROWTH_PACE,
            DEFAULT_GROWTH_PACE,
        );
        self.growth_pace = p;
        let def = Self::from_growth_pace(p);

        self.kcal_per_fat_gain =
            sanitize_range(self.kcal_per_fat_gain, 1.0, 500.0, def.kcal_per_fat_gain);
        self.kcal_per_fat_burn =
            sanitize_range(self.kcal_per_fat_burn, 1.0, 500.0, def.kcal_per_fat_burn);
        self.kcal_per_muscle_gain = sanitize_range(
            self.kcal_per_muscle_gain,
            1.0,
            500.0,
            def.kcal_per_muscle_gain,
        );
        self.energy_balance_limit_kcal = sanitize_range(
            self.energy_balance_limit_kcal,
            50.0,
            1000.0,
            def.energy_balance_limit_kcal,
        );
        self.energy_deadband_kcal = sanitize_range(
            self.energy_deadband_kcal,
            0.0,
            self.energy_balance_limit_kcal.min(200.0),
            def.energy_deadband_kcal,
        );
        self.conversion_fraction_per_hour = sanitize_range(
            self.conversion_fraction_per_hour,
            0.001,
            0.50,
            def.conversion_fraction_per_hour,
        );
        self.active_muscle_threshold_kcal = sanitize_range(
            self.active_muscle_threshold_kcal,
            0.0,
            200.0,
            def.active_muscle_threshold_kcal,
        );
        self.muscle_diversion_ratio = sanitize_range(
            self.muscle_diversion_ratio,
            0.0,
            0.75,
            def.muscle_diversion_ratio,
        );
        self.low_fat_muscle_threshold = sanitize_range(
            self.low_fat_muscle_threshold,
            0.0,
            40.0,
            def.low_fat_muscle_threshold,
        );
        self.low_fat_muscle_loss_ratio = sanitize_range(
            self.low_fat_muscle_loss_ratio,
            0.0,
            1.0,
            def.low_fat_muscle_loss_ratio,
        );
        self.daily_fat_gain_cap =
            sanitize_range(self.daily_fat_gain_cap, 0.5, 20.0, def.daily_fat_gain_cap);
        self.daily_fat_loss_cap =
            sanitize_range(self.daily_fat_loss_cap, 0.5, 20.0, def.daily_fat_loss_cap);
        self.bmr_base_kcal_per_hour = sanitize_range(
            self.bmr_base_kcal_per_hour,
            2.0,
            30.0,
            def.bmr_base_kcal_per_hour,
        );
        self.kcal_per_100_steps =
            sanitize_range(self.kcal_per_100_steps, 0.0, 10.0, def.kcal_per_100_steps);

        self.meal_refuse_fullness = sanitize_range(
            self.meal_refuse_fullness,
            0.20,
            1.0,
            def.meal_refuse_fullness,
        );
        self.meal_partial_fullness = sanitize_range(
            self.meal_partial_fullness,
            0.05,
            self.meal_refuse_fullness,
            def.meal_partial_fullness.min(self.meal_refuse_fullness),
        );
        self.meal_refuse_hunger =
            sanitize_range(self.meal_refuse_hunger, 0.0, 50.0, def.meal_refuse_hunger);
        self.water_refuse_fullness = sanitize_range(
            self.water_refuse_fullness,
            0.50,
            1.0,
            def.water_refuse_fullness,
        );
        self.treat_refuse_fullness = sanitize_range(
            self.treat_refuse_fullness,
            0.50,
            1.0,
            def.treat_refuse_fullness,
        );
        self.treat_refuse_satiation = sanitize_range(
            self.treat_refuse_satiation,
            0.20,
            1.0,
            def.treat_refuse_satiation,
        );
        self.treat_joy_exponent =
            sanitize_range(self.treat_joy_exponent, 0.25, 4.0, def.treat_joy_exponent);
        self.stomach_drain_awake_per_hour = sanitize_range(
            self.stomach_drain_awake_per_hour,
            0.01,
            2.0,
            def.stomach_drain_awake_per_hour,
        );
        self.stomach_drain_sleep_per_hour = sanitize_range(
            self.stomach_drain_sleep_per_hour,
            0.01,
            2.0,
            def.stomach_drain_sleep_per_hour,
        );
        self.treat_satiation_decay_per_hour = sanitize_range(
            self.treat_satiation_decay_per_hour,
            0.01,
            2.0,
            def.treat_satiation_decay_per_hour,
        );
        self.immediate_hunger_relief_ratio = sanitize_range(
            self.immediate_hunger_relief_ratio,
            0.0,
            1.0,
            def.immediate_hunger_relief_ratio,
        );

        self.social_enter_fatigue = sanitize_range(
            self.social_enter_fatigue,
            0.05,
            0.80,
            def.social_enter_fatigue,
        );
        let min_exit = (self.social_enter_fatigue + 0.05).min(0.95);
        self.social_exit_fatigue = sanitize_range(
            self.social_exit_fatigue,
            min_exit,
            0.95,
            def.social_exit_fatigue.max(min_exit),
        );
        self.social_pet_drain_per_sec = sanitize_range(
            self.social_pet_drain_per_sec,
            0.001,
            0.50,
            def.social_pet_drain_per_sec,
        );
        self.social_play_cost =
            sanitize_range(self.social_play_cost, 0.0, 0.50, def.social_play_cost);
        self.social_recover_per_min = sanitize_range(
            self.social_recover_per_min,
            0.01,
            1.0,
            def.social_recover_per_min,
        );
        self.social_sleep_recover_mult = sanitize_range(
            self.social_sleep_recover_mult,
            1.0,
            4.0,
            def.social_sleep_recover_mult,
        );
        self.trust_daily_cap_override = self.trust_daily_cap_override.map(|cap| {
            let fallback = (2.5 * p.sqrt()).clamp(2.5, 5.5);
            sanitize_range(cap, 0.5, 50.0, fallback)
        });
    }

    /// 返回经清洗后的只读副本。
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }
}

fn sanitize_range(raw: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if raw.is_finite() {
        raw.clamp(lo, hi)
    } else {
        fallback.clamp(lo, hi)
    }
}
