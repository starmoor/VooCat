//! 领养纪念日 / 固定节假日彩蛋与久坐 / 深夜主动关怀引擎（纯 `whisker-core` 零外部依赖）。
//! 接收公历日期、本地时分、首次领养日期与连续活跃分钟数，输出克制、有温度的一次性彩蛋或长冷却关怀气泡，并严格服从全屏/会议/番茄钟静默专注/勿扰/密码框门控。

use crate::time::{LocalDay, MonoMs};

use super::World;

/// 触发久坐起身/喝水关怀的连续高强度工作阈值（分钟）。
pub const CARE_SEDENTARY_THRESHOLD_MINS: u32 = 90;
/// 触发深夜早睡关怀的最低连续活跃阈值（分钟），避免刚开机/轻晃鼠标误报。
pub const CARE_LATE_NIGHT_ACTIVE_MINS: u32 = 15;
/// 两次久坐或深夜主动关怀之间的最短冷却时长（毫秒，60 分钟）。
pub const CARE_NUDGE_COOLDOWN_MS: u64 = 60 * 60 * 1_000;
/// 领养满月纪念日里程碑（天）。
pub const ADOPTION_FULL_MONTH_DAYS: i64 = 30;
/// 领养满一年里程碑（天）。
pub const ADOPTION_FIRST_YEAR_DAYS: i64 = 365;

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

/// 纪念日 / 节假日 / 久坐 / 深夜关怀判定输入。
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
    /// 当前单调时钟（用于 60 分钟长冷却判定）。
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
    /// 深夜（23:30~04:00）仍在高频活动时的轻柔早睡关怀。
    LateNightRest,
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

const LATE_NIGHT_MESSAGES: [&str; 2] = [
    "夜深啦，早点合上电脑去睡个好觉吧。",
    "星星都困了，今天先到这里去休息好不好？",
];

/// 纯确定性纪念日彩蛋与久坐/深夜关怀状态机（零堆分配、零外部依赖）。
#[derive(Debug, Clone, Default)]
pub struct CareNudgeEngine {
    last_celebration_day: Option<LocalDay>,
    last_care_at: Option<MonoMs>,
    care_cycle: u8,
}

impl CareNudgeEngine {
    pub const fn new() -> Self {
        Self {
            last_celebration_day: None,
            last_care_at: None,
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

    /// 评估当前时刻是否应弹出纪念日/节假日彩蛋或久坐/深夜轻柔关怀。
    ///
    /// 命中静默门控时直接返回 `None` 且不消耗当日彩蛋名额或冷却计时。
    pub fn evaluate(&mut self, input: CareNudgeInput) -> Option<CareNudge> {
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

        // 2. 久坐与深夜关怀：严格遵守 >= 60 分钟长冷却。
        if let Some(prev) = self.last_care_at
            && input.now.0.saturating_sub(prev.0) < CARE_NUDGE_COOLDOWN_MS
        {
            return None;
        }

        if is_late_night(input.local_hour, input.local_minute)
            && input.continuous_active_mins >= CARE_LATE_NIGHT_ACTIVE_MINS
        {
            self.last_care_at = Some(input.now);
            let msg = LATE_NIGHT_MESSAGES[usize::from(self.care_cycle) % LATE_NIGHT_MESSAGES.len()];
            self.care_cycle = self.care_cycle.wrapping_add(1);
            return Some(CareNudge {
                kind: CareNudgeKind::LateNightRest,
                message: msg,
            });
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
}

/// 判断本地时分是否落入深夜关怀窗口（`>= 23:30` 或 `< 04:00`）。
pub const fn is_late_night(hour: u8, minute: u8) -> bool {
    (hour == 23 && minute >= 30) || hour < 4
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
