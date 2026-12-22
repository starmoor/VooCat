//! 领养纪念日 / 固定节假日彩蛋与久坐 / 熬夜通宵分级主动关怀引擎（纯 `whisker-core` 零外部依赖）。
//! 接收公历日期、本地时分、可配置就寝时间、性格与心情、首次领养日期与连续活跃分钟数，
//! 输出克制、有温度的一次性彩蛋或长冷却两档夜猫子关怀气泡，并严格服从全屏/会议/番茄钟静默专注/勿扰/密码框门控。

use crate::time::{LocalDay, MonoMs};

use super::World;

/// 触发久坐起身/喝水关怀的连续高强度工作阈值（分钟）。
pub const CARE_SEDENTARY_THRESHOLD_MINS: u32 = 90;
/// 触发熬夜/通宵关怀的最低连续活跃阈值（分钟），避免刚开机/轻晃鼠标误报。
pub const CARE_LATE_NIGHT_ACTIVE_MINS: u32 = 15;
/// 两次久坐主动关怀之间的最短冷却时长（毫秒，60 分钟）。
pub const CARE_NUDGE_COOLDOWN_MS: u64 = 60 * 60 * 1_000;
/// 默认就寝时间：23:30。
pub const DEFAULT_BEDTIME_HOUR: u8 = 23;
pub const DEFAULT_BEDTIME_MINUTE: u8 = 30;
/// 通宵守护档窗口：`02:00..=05:30`。
pub const ALL_NIGHTER_START_HOUR: u8 = 2;
pub const ALL_NIGHTER_END_HOUR: u8 = 5;
pub const ALL_NIGHTER_END_MINUTE: u8 = 30;
/// 熬夜催睡档最短冷却时长（毫秒，50 分钟）。
pub const CARE_BEDTIME_COOLDOWN_MS: u64 = 50 * 60 * 1_000;
/// 通宵守护档最短冷却时长（毫秒，90 分钟）。
pub const CARE_ALL_NIGHTER_COOLDOWN_MS: u64 = 90 * 60 * 1_000;
/// 单夜熬夜催睡档最大触发次数。
pub const CARE_BEDTIME_MAX_PER_NIGHT: u8 = 2;
/// 单夜通宵守护档最大触发次数。
pub const CARE_ALL_NIGHTER_MAX_PER_NIGHT: u8 = 2;
/// 领养满月纪念日里程碑（天）。
pub const ADOPTION_FULL_MONTH_DAYS: i64 = 30;
/// 领养满一年里程碑（天）。
pub const ADOPTION_FIRST_YEAR_DAYS: i64 = 365;

const ALL_NIGHTER_START_MINS: u16 = (ALL_NIGHTER_START_HOUR as u16) * 60;
const ALL_NIGHTER_END_MINS: u16 =
    (ALL_NIGHTER_END_HOUR as u16) * 60 + (ALL_NIGHTER_END_MINUTE as u16);

/// 常见固定公历节假日彩蛋类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolidayKind {
    /// 元旦（1 月 1 日）。
    NewYear,
    /// 情人节（2 月 14 日）。
    ValentinesDay,
    /// 劳动节（5 月 1 日）。
    LaborDay,
    /// 儿童节（6 月 1 日）。
    ChildrensDay,
    /// 国庆节（10 月 1 日）。
    NationalDay,
    /// 圣诞节（12 月 25 日）。
    Christmas,
}

impl HolidayKind {
    /// 按公历月日识别常见固定节假日。
    pub const fn from_month_day(month: u32, day: u32) -> Option<Self> {
        match (month, day) {
            (1, 1) => Some(Self::NewYear),
            (2, 14) => Some(Self::ValentinesDay),
            (5, 1) => Some(Self::LaborDay),
            (6, 1) => Some(Self::ChildrensDay),
            (10, 1) => Some(Self::NationalDay),
            (12, 25) => Some(Self::Christmas),
            _ => None,
        }
    }

    /// 对应节假日的专属问候文案。
    pub const fn greeting(self) -> &'static str {
        match self {
            Self::NewYear => "新年快乐呀！今年也要一起窝在桌边。",
            Self::ValentinesDay => "今天空气甜甜的，给你一个小爱心喵。",
            Self::LaborDay => "辛苦啦，假期记得多伸伸懒腰歇一歇。",
            Self::ChildrensDay => "儿童节快乐，大人今天也可以当小朋友！",
            Self::NationalDay => "假期愉快呀，有空记得带我晒晒太阳。",
            Self::Christmas => "圣诞快乐！我的袜子已经挂在桌角啦。",
        }
    }
}

/// 静默与隐私门控集合（任一项为真即彻底静默，不弹出彩蛋或关怀气泡）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CareQuietGates {
    pub fullscreen: bool,
    pub meeting: bool,
    pub pomodoro_quiet_focus: bool,
    pub do_not_disturb: bool,
    pub password_focus: bool,
}

impl CareQuietGates {
    /// 是否命中任一静默门控。
    pub const fn is_quiet(self) -> bool {
        self.fullscreen
            || self.meeting
            || self.pomodoro_quiet_focus
            || self.do_not_disturb
            || self.password_focus
    }
}

/// 夜猫子守护分档（ID-91）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NightOwlTier {
    /// 熬夜催睡档：超过配置就寝时间至 `01:59`。
    Bedtime,
    /// 通宵守护档：`02:00..=05:30` 凌晨深水区持续活跃。
    AllNighter,
}

/// 关怀文案性格基调（由粘人度与傲娇度归一化派生）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CareTone {
    /// 均衡温柔。
    #[default]
    Balanced,
    /// 粘人撒娇。
    Clingy,
    /// 傲娇口嫌体正直。
    Tsundere,
}

impl CareTone {
    /// 按用户配置的粘人度/傲娇度（`0..=100`）选择主导关怀语气。
    pub const fn from_traits(clinginess: u8, tsundere: u8) -> Self {
        if tsundere >= 60 && tsundere > clinginess {
            Self::Tsundere
        } else if clinginess >= 60 && clinginess >= tsundere {
            Self::Clingy
        } else {
            Self::Balanced
        }
    }
}

/// 夜猫子守护可配置参数（就寝时间 + 性格语气 + 实时心情底分）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NightOwlConfig {
    /// 用户配置的就寝时刻 `(hour, minute)`；`None` 表示关闭熬夜/通宵提醒。
    pub bedtime: Option<(u8, u8)>,
    /// 主导性格语气。
    pub tone: CareTone,
    /// 实时心情底分（`0.0..=1.0`，用于微调台词温度）。
    pub mood_score: f32,
}

impl Default for NightOwlConfig {
    fn default() -> Self {
        Self {
            bedtime: Some((DEFAULT_BEDTIME_HOUR, DEFAULT_BEDTIME_MINUTE)),
            tone: CareTone::Balanced,
            mood_score: 0.65,
        }
    }
}

/// 纪念日 / 节假日 / 久坐 / 熬夜通宵关怀判定输入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CareNudgeInput {
    /// 当前公历本地日期。
    pub today: LocalDay,
    /// 当前本地小时（`0..=23`）。
    pub local_hour: u8,
    /// 当前本地分钟（`0..=59`）。
    pub local_minute: u8,
    /// 首次领养日期（未知时为 `None`）。
    pub adopted_day: Option<LocalDay>,
    /// 当前连续高强度专注/活跃分钟数。
    pub continuous_active_mins: u32,
    /// 当前单调时钟（用于长冷却判定）。
    pub now: MonoMs,
    /// 静默与隐私门控快照。
    pub gates: CareQuietGates,
}

/// 主动关怀或纪念日/节假日彩蛋分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CareNudgeKind {
    /// 领养满月（30 天）纪念彩蛋。
    AdoptionMonthAnniversary,
    /// 领养周年纪念彩蛋（满 365 天或整年纪念日）。
    AdoptionYearAnniversary { years: u32 },
    /// 常见固定公历节假日专属问候。
    Holiday(HolidayKind),
    /// 连续高强度工作超阈值（默认 90 分钟）的轻柔喝水/拉伸关怀。
    SedentaryBreak,
    /// 熬夜催睡档（超过就寝时间至 `01:59` 仍在活跃时的温柔早睡关怀）。
    LateNightRest,
    /// 通宵守护档（`02:00..=05:30` 凌晨深水区仍在活跃时的喝水/护眼/补觉关怀）。
    AllNighterGuard,
}

/// 引擎输出的一条主动问候或关怀气泡建议。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CareNudge {
    pub kind: CareNudgeKind,
    pub message: &'static str,
}

const SEDENTARY_MESSAGES: [&str; 2] = [
    "忙了好久啦，起来倒杯温水活动下肩膀吧。",
    "已经专注一阵子了，眺望远处歇一分钟喵。",
];

/// 纯确定性纪念日彩蛋与久坐/熬夜通宵分级关怀状态机（零堆分配、零外部依赖）。
#[derive(Debug, Clone, Default)]
pub struct CareNudgeEngine {
    last_celebration_day: Option<LocalDay>,
    last_care_at: Option<MonoMs>,
    last_bedtime_at: Option<MonoMs>,
    last_all_nighter_at: Option<MonoMs>,
    last_night_epoch: Option<i64>,
    bedtime_count: u8,
    all_nighter_count: u8,
    care_cycle: u8,
}

impl CareNudgeEngine {
    pub const fn new() -> Self {
        Self {
            last_celebration_day: None,
            last_care_at: None,
            last_bedtime_at: None,
            last_all_nighter_at: None,
            last_night_epoch: None,
            bedtime_count: 0,
            all_nighter_count: 0,
            care_cycle: 0,
        }
    }

    /// 最近一次已触发纪念日/节假日彩蛋的日期。
    pub const fn last_celebration_day(&self) -> Option<LocalDay> {
        self.last_celebration_day
    }

    /// 最近一次已触发久坐/深夜关怀的单调时刻。
    pub const fn last_care_at(&self) -> Option<MonoMs> {
        self.last_care_at
    }

    /// 当前夜次已触发的熬夜催睡次数。
    pub const fn bedtime_count(&self) -> u8 {
        self.bedtime_count
    }

    /// 当前夜次已触发的通宵守护次数。
    pub const fn all_nighter_count(&self) -> u8 {
        self.all_nighter_count
    }

    /// 使用默认夜猫子配置（`23:30`、均衡语气）评估关怀触发。
    pub fn evaluate(&mut self, input: CareNudgeInput) -> Option<CareNudge> {
        self.evaluate_with_night_owl(input, NightOwlConfig::default())
    }

    /// 按显式夜猫子配置评估纪念日/节假日彩蛋、熬夜催睡、通宵守护与久坐关怀。
    ///
    /// 命中静默门控时直接返回 `None` 且不消耗当日彩蛋名额、单夜次数或冷却计时。
    pub fn evaluate_with_night_owl(
        &mut self,
        input: CareNudgeInput,
        cfg: NightOwlConfig,
    ) -> Option<CareNudge> {
        if input.gates.is_quiet() {
            return None;
        }

        // 1. 当日纪念日 / 固定节假日彩蛋（每天最多触发一次）。
        if self.last_celebration_day != Some(input.today)
            && let Some(celebration) = check_celebration(input.today, input.adopted_day)
        {
            self.last_celebration_day = Some(input.today);
            return Some(celebration);
        }

        // 2. 夜次切换时清零单夜计数（凌晨 00:00..11:59 归属前一日夜间）。
        let night_epoch = night_session_epoch(input.today, input.local_hour);
        if self.last_night_epoch != Some(night_epoch) {
            self.last_night_epoch = Some(night_epoch);
            self.bedtime_count = 0;
            self.all_nighter_count = 0;
        }

        // 3. 分级夜猫子守护：熬夜催睡 / 通宵守护（严格遵守长冷却与单夜上限）。
        if input.continuous_active_mins >= CARE_LATE_NIGHT_ACTIVE_MINS
            && let Some(tier) =
                classify_night_owl(input.local_hour, input.local_minute, cfg.bedtime)
        {
            let allowed = match tier {
                NightOwlTier::Bedtime => {
                    self.bedtime_count < CARE_BEDTIME_MAX_PER_NIGHT
                        && self.cooldown_elapsed(
                            self.last_care_at,
                            input.now,
                            CARE_NUDGE_COOLDOWN_MS,
                        )
                        && self.cooldown_elapsed(
                            self.last_bedtime_at,
                            input.now,
                            CARE_BEDTIME_COOLDOWN_MS,
                        )
                }
                NightOwlTier::AllNighter => {
                    self.all_nighter_count < CARE_ALL_NIGHTER_MAX_PER_NIGHT
                        && self.cooldown_elapsed(
                            self.last_care_at,
                            input.now,
                            CARE_BEDTIME_COOLDOWN_MS,
                        )
                        && self.cooldown_elapsed(
                            self.last_all_nighter_at,
                            input.now,
                            CARE_ALL_NIGHTER_COOLDOWN_MS,
                        )
                }
            };
            if allowed {
                self.last_care_at = Some(input.now);
                let message = night_owl_message(tier, cfg.tone, cfg.mood_score, self.care_cycle);
                self.care_cycle = self.care_cycle.wrapping_add(1);
                let kind = match tier {
                    NightOwlTier::Bedtime => {
                        self.last_bedtime_at = Some(input.now);
                        self.bedtime_count = self.bedtime_count.saturating_add(1);
                        CareNudgeKind::LateNightRest
                    }
                    NightOwlTier::AllNighter => {
                        self.last_all_nighter_at = Some(input.now);
                        self.all_nighter_count = self.all_nighter_count.saturating_add(1);
                        CareNudgeKind::AllNighterGuard
                    }
                };
                return Some(CareNudge { kind, message });
            }
            // 夜猫子窗口内冷却未满或已达上限时，不再降级回久坐提醒，避免刷屏。
            return None;
        }

        // 4. 久坐关怀：严格遵守 >= 60 分钟长冷却。
        if !self.cooldown_elapsed(self.last_care_at, input.now, CARE_NUDGE_COOLDOWN_MS) {
            return None;
        }
        if input.continuous_active_mins >= CARE_SEDENTARY_THRESHOLD_MINS {
            self.last_care_at = Some(input.now);
            let msg = SEDENTARY_MESSAGES[usize::from(self.care_cycle) % SEDENTARY_MESSAGES.len()];
            self.care_cycle = self.care_cycle.wrapping_add(1);
            return Some(CareNudge {
                kind: CareNudgeKind::SedentaryBreak,
                message: msg,
            });
        }

        None
    }

    const fn cooldown_elapsed(&self, prev: Option<MonoMs>, now: MonoMs, cooldown_ms: u64) -> bool {
        match prev {
            Some(p) => now.0.saturating_sub(p.0) >= cooldown_ms,
            None => true,
        }
    }
}

/// 按本地时分与可配置就寝时间判定夜猫子分档（支持跨午夜）。
pub const fn classify_night_owl(
    hour: u8,
    minute: u8,
    bedtime: Option<(u8, u8)>,
) -> Option<NightOwlTier> {
    let Some((bh, bm)) = bedtime else {
        return None;
    };
    if hour > 23 || minute > 59 || bh > 23 || bm > 59 {
        return None;
    }
    let now_mins = (hour as u16) * 60 + (minute as u16);
    let bed_mins = (bh as u16) * 60 + (bm as u16);

    // 若用户把就寝时间设在凌晨 02:00..=05:30 之间，仅在该时间之后进入通宵守护档。
    if bed_mins >= ALL_NIGHTER_START_MINS && bed_mins <= ALL_NIGHTER_END_MINS {
        return if now_mins >= bed_mins && now_mins <= ALL_NIGHTER_END_MINS {
            Some(NightOwlTier::AllNighter)
        } else {
            None
        };
    }

    // 常规深夜窗口：02:00..=05:30 统一视为通宵守护档。
    if now_mins >= ALL_NIGHTER_START_MINS && now_mins <= ALL_NIGHTER_END_MINS {
        return Some(NightOwlTier::AllNighter);
    }

    // 熬夜催睡窗口：跨午夜 [bedtime, 01:59]。
    let in_bedtime = if bed_mins >= ALL_NIGHTER_START_MINS {
        now_mins >= bed_mins || now_mins < ALL_NIGHTER_START_MINS
    } else {
        now_mins >= bed_mins && now_mins < ALL_NIGHTER_START_MINS
    };
    if in_bedtime {
        Some(NightOwlTier::Bedtime)
    } else {
        None
    }
}

/// 按「档位 × 性格语气 × 心情」挑选不重样的暖心提醒文案。
pub fn night_owl_message(
    tier: NightOwlTier,
    tone: CareTone,
    mood_score: f32,
    cycle: u8,
) -> &'static str {
    let low_mood = !mood_score.is_finite() || mood_score < 0.45;
    match (tier, tone, low_mood) {
        (NightOwlTier::Bedtime, CareTone::Balanced, false) => {
            if cycle.is_multiple_of(2) {
                "夜深啦，早点合上电脑去睡个好觉吧。"
            } else {
                "星星都困了，今天先到这里去休息好不好？"
            }
        }
        (NightOwlTier::Bedtime, CareTone::Balanced, true) => {
            "今晚辛苦啦，别再硬扛了，去被窝里好好抱自己一下吧。"
        }
        (NightOwlTier::Bedtime, CareTone::Clingy, false) => {
            "陪我早点睡嘛，明天醒来第一眼我还想见你喵。"
        }
        (NightOwlTier::Bedtime, CareTone::Clingy, true) => {
            "我贴着你蹭蹭…先关灯歇一会儿好不好，我有点心疼你。"
        }
        (NightOwlTier::Bedtime, CareTone::Tsundere, false) => {
            "哼，才不是特意催你睡呢…只是黑眼圈变重会丑的。"
        }
        (NightOwlTier::Bedtime, CareTone::Tsundere, true) => {
            "喂，别以为我没看出你累了，快去躺着，剩下的明天再说。"
        }
        (NightOwlTier::AllNighter, CareTone::Balanced, false) => {
            if cycle.is_multiple_of(2) {
                "凌晨啦，快喝口温水揉揉眼睛，能收工就早点补觉吧。"
            } else {
                "天快亮前最耗神啦，记得让眼睛歇一歇，尽快躺会儿哦。"
            }
        }
        (NightOwlTier::AllNighter, CareTone::Balanced, true) => {
            "已经熬到凌晨了…先喝口水喘口气，别把自己逼太紧呀。"
        }
        (NightOwlTier::AllNighter, CareTone::Clingy, false) => {
            "通宵太伤身啦，我急得直转圈，快喝口水去补一会儿觉嘛。"
        }
        (NightOwlTier::AllNighter, CareTone::Clingy, true) => {
            "呜，凌晨了还在忙吗…我会安静陪你，但记得护好眼睛喝口水。"
        }
        (NightOwlTier::AllNighter, CareTone::Tsundere, false) => {
            "居然还在熬？本喵可不陪你变熊猫眼，快喝水关机睡觉去。"
        }
        (NightOwlTier::AllNighter, CareTone::Tsundere, true) => {
            "真是拿你没办法…喝口温水歇歇眼睛，忙完这点立刻去补觉！"
        }
    }
}

/// 判断本地时分是否落入默认深夜关怀窗口（`>= 23:30` 或 `< 04:00`）。
pub const fn is_late_night(hour: u8, minute: u8) -> bool {
    (hour == 23 && minute >= 30) || hour < 4
}

/// 计算夜次归属纪元日（`00:00..11:59` 归入前一日夜间，确保跨午夜单夜上限连贯）。
fn night_session_epoch(today: LocalDay, hour: u8) -> i64 {
    if hour < 12 {
        today.epoch_days() - 1
    } else {
        today.epoch_days()
    }
}

/// 拆分 `LocalDay(YYYYMMDD)` 为 `(year, month, day)`。
const fn split_day(day: LocalDay) -> (u32, u32, u32) {
    (day.0 / 10_000, day.0 / 100 % 100, day.0 % 100)
}

const fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn check_celebration(today: LocalDay, adopted_day: Option<LocalDay>) -> Option<CareNudge> {
    if let Some(adopted) = adopted_day
        && let Some(anniversary) = check_adoption_anniversary(today, adopted)
    {
        return Some(anniversary);
    }
    let (_, month, day) = split_day(today);
    HolidayKind::from_month_day(month, day).map(|holiday| CareNudge {
        kind: CareNudgeKind::Holiday(holiday),
        message: holiday.greeting(),
    })
}

fn check_adoption_anniversary(today: LocalDay, adopted: LocalDay) -> Option<CareNudge> {
    let delta_days = today.epoch_days() - adopted.epoch_days();
    if delta_days <= 0 {
        return None;
    }

    let (ty, tm, td) = split_day(today);
    let (ay, am, ad) = split_day(adopted);
    let whole_year_match = ty > ay
        && ((tm == am && td == ad)
            || (am == 2 && ad == 29 && !is_leap_year(ty) && tm == 2 && td == 28));
    if whole_year_match {
        let years = ty - ay;
        return Some(CareNudge {
            kind: CareNudgeKind::AdoptionYearAnniversary { years },
            message: if years == 1 {
                "我们相伴整整一周年啦！谢谢你一直照顾我。"
            } else {
                "领养周年快乐呀！又一起走过暖暖的一年。"
            },
        });
    }
    if delta_days == ADOPTION_FIRST_YEAR_DAYS {
        return Some(CareNudge {
            kind: CareNudgeKind::AdoptionYearAnniversary { years: 1 },
            message: "我们相伴满 365 天啦！谢谢你一直照顾我。",
        });
    }
    if delta_days == ADOPTION_FULL_MONTH_DAYS {
        return Some(CareNudge {
            kind: CareNudgeKind::AdoptionMonthAnniversary,
            message: "今天是我们相遇满月啦，以后也要继续贴贴！",
        });
    }
    None
}

impl World {
    /// 导出当前内核感知态对应的 `CareQuietGates`，供运行时驱动 `CareNudgeEngine` 时直接透传。
    pub fn care_quiet_gates(&self) -> CareQuietGates {
        let fullscreen = self.perception.has_fullscreen();
        let meeting = self.perception.is_quiet() && !fullscreen;
        CareQuietGates {
            fullscreen,
            meeting,
            pomodoro_quiet_focus: self.pomodoro.is_quiet_focus(),
            do_not_disturb: self.do_not_disturb,
            password_focus: self.perception.password_focus || self.cover.is_active(),
        }
    }
}
