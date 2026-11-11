//! 心思：规则版的提醒与问候。看信号、时间与数值，决定要不要叫醒猫、想说哪一类话。
//! 话本身不在这里。内核只交出说话意图 `Effect::Speak`，带着原因，话由运行时去问 mod 的 speech 钩子，
//! 默认台词在随程序一起发的内置 mod 里。停掉那个 mod，猫就只剩动作。手动提醒的文字是主人写的，随意图一起交出去。
//! 配了大模型时由它接着换说法，内核不知道有没有大模型。

use crate::{
    perceive::{Presence, Signal},
    stats::{Action, Needs},
    time::{LocalDay, LocalTime, UnixMs},
};

/// 一次想说话，以及说话时猫顺手做的事。`text` 只有手动提醒才有内容，别的原因它是空的，话由 mod 给。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    pub text: String,
    /// 显示多久，毫秒。
    pub ms: u64,
    /// 说话时猫自己的动作，比如提醒主人喝水时它也去喝。
    pub with: Option<Action>,
    /// 为什么说这句。大模型接手时要知道刚发生了什么。
    pub reason: Reason,
}

/// 猫想说话的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// 主人回来了，离开了多少分钟，是哪一种回来。
    Returned {
        minutes: u64,
        back: Back,
    },
    /// 连续工作满多少分钟。
    WorkStreak {
        minutes: u32,
    },
    /// 电脑睡了多少分钟后醒来。
    Resumed {
        minutes: u64,
    },
    Water,
    /// 一天的第一次照面，电脑重启后也算。
    Morning,
    /// 手动设的定时提醒。
    Reminder {
        id: String,
    },
    /// 猫自己饿了或渴了。
    Hungry,
    Thirsty,
    /// 主人摸了它、喂了它或者陪它玩。
    Petted {
        action: Action,
    },
    /// 动作或微动作附带的轻量插曲台词（不走大模型、不顶气泡、不叫醒睡猫）。
    Flavor(FlavorReason),
}

/// 内置 `Flavor` 台词原因总数，与 `FlavorReason::index()` 一一对应。
pub const FLAVOR_COUNT: usize = 11;

/// 动作/微动作插曲台词键，对应 `default-lines/init.lua` 中的 11 组台词池。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlavorReason {
    HeldCalm,
    HeldStruggle,
    Dropped,
    Sneeze,
    Stumble,
    TailGlance,
    TypeMash,
    GroomPause,
    Groom,
    Yawn,
    Dizzy,
}

impl FlavorReason {
    /// 全部 11 个插曲台词原因按固定下标顺序排列。
    pub const ALL: [FlavorReason; FLAVOR_COUNT] = [
        FlavorReason::HeldCalm,
        FlavorReason::HeldStruggle,
        FlavorReason::Dropped,
        FlavorReason::Sneeze,
        FlavorReason::Stumble,
        FlavorReason::TailGlance,
        FlavorReason::TypeMash,
        FlavorReason::GroomPause,
        FlavorReason::Groom,
        FlavorReason::Yawn,
        FlavorReason::Dizzy,
    ];

    /// 紧凑数组下标。
    pub const fn index(self) -> usize {
        match self {
            FlavorReason::HeldCalm => 0,
            FlavorReason::HeldStruggle => 1,
            FlavorReason::Dropped => 2,
            FlavorReason::Sneeze => 3,
            FlavorReason::Stumble => 4,
            FlavorReason::TailGlance => 5,
            FlavorReason::TypeMash => 6,
            FlavorReason::GroomPause => 7,
            FlavorReason::Groom => 8,
            FlavorReason::Yawn => 9,
            FlavorReason::Dizzy => 10,
        }
    }

    /// 给 mod `speech` 钩子与日志使用的稳定键名。
    pub const fn key(self) -> &'static str {
        match self {
            FlavorReason::HeldCalm => "held_calm",
            FlavorReason::HeldStruggle => "held_struggle",
            FlavorReason::Dropped => "dropped",
            FlavorReason::Sneeze => "sneeze",
            FlavorReason::Stumble => "stumble",
            FlavorReason::TailGlance => "tail_glance",
            FlavorReason::TypeMash => "type_mash",
            FlavorReason::GroomPause => "groom_pause",
            FlavorReason::Groom => "groom",
            FlavorReason::Yawn => "yawn",
            FlavorReason::Dizzy => "dizzy",
        }
    }
}

const _: () = {
    let mut i = 0;
    while i < FLAVOR_COUNT {
        assert!(FlavorReason::ALL[i].index() == i);
        i += 1;
    }
};

/// 说话意图分级，决定运行时是否交给大模型改写以及是否允许覆盖气泡。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakTier {
    /// 饿渴或用户手动提醒。
    Urgent,
    /// 问候、回来、久坐、喝水与照顾反应。
    Reaction,
    /// 动作/微动作插曲台词：不送大模型、丢弃全部副作用意图（如 `Say`/`Act`/`Remember`/`SetReminder`）、不拉长显示下限。
    Flavor,
}

/// 回来的哪一种，按时段与离开的时长定。内核只定到这一步，说什么话由 mod 按它挑。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// 午饭时段回来，走的时间不超过一顿饭。
    Lunch,
    /// 晚饭时段回来，走的时间不超过一顿饭。
    Dinner,
    /// 出去久了，好久不见。
    Long,
    /// 其余的回来，打个招呼。
    Short,
}

impl Reason {
    /// 这一类话的名字。默认台词的 mod 按它挑话，日志与 `voocat status` 也用它。
    pub fn key(&self) -> &'static str {
        match self {
            Reason::Returned {
                back: Back::Lunch, ..
            } => "returned_lunch",
            Reason::Returned {
                back: Back::Dinner, ..
            } => "returned_dinner",
            Reason::Returned {
                back: Back::Long, ..
            } => "returned_long",
            Reason::Returned {
                back: Back::Short, ..
            } => "returned",
            Reason::WorkStreak { .. } => "work_streak",
            Reason::Resumed { .. } => "resumed",
            Reason::Water => "water",
            Reason::Morning => "morning",
            Reason::Reminder { .. } => "reminder",
            Reason::Hungry => "hungry",
            Reason::Thirsty => "thirsty",
            Reason::Petted { .. } => "petted",
            Reason::Flavor(flavor) => flavor.key(),
        }
    }

    /// 返回该说话原因的优先级档位。
    pub fn speak_tier(&self) -> SpeakTier {
        match self {
            Reason::Hungry | Reason::Thirsty | Reason::Reminder { .. } => SpeakTier::Urgent,
            Reason::Flavor(_) => SpeakTier::Flavor,
            Reason::Returned { .. }
            | Reason::WorkStreak { .. }
            | Reason::Resumed { .. }
            | Reason::Water
            | Reason::Morning
            | Reason::Petted { .. } => SpeakTier::Reaction,
        }
    }
}

mod reminder;
use reminder::DAILY_GRACE_SECS;
pub use reminder::{Reminder, ReminderSchedule};

/// 两句没人问的话之间的最短间隔，免得猫唠叨。
const MIN_GAP_MS: u64 = 45_000;
/// 喝水提醒的间隔。
const WATER_EVERY_MS: u64 = 55 * 60_000;
/// 连续工作满这么多分钟提醒起来走走。信号每 25 分钟一个刻度。
const STRETCH_AT_MINUTES: u32 = 50;
/// 离开不到这么久不专门打招呼。
const AWAY_MIN_MS: u64 = 60_000;
/// 一顿饭的时间上限，超过就不问吃了什么。
const MEAL_MAX_MS: u64 = 3 * 3_600_000;
/// 离开这么久以上算“好久不见”。
const LONG_AWAY_MS: u64 = 3 * 3_600_000;
/// 午饭与晚饭的时间窗，自零点起的秒数。
const LUNCH: (u32, u32) = (11 * 3600, 14 * 3600);
const DINNER: (u32, u32) = (17 * 3600 + 1800, 20 * 3600 + 1800);
/// 早上问候只在这个时间窗内说。
const MORNING: (u32, u32) = (5 * 3600, 11 * 3600);
/// 睡眠醒来超过这么久才值得说一声。
const RESUME_MIN_MS: u64 = 30 * 60_000;
/// 猫喊饿之后，主人不理它就隔这么久再喊一次。
const BEG_EVERY_MS: u64 = 10 * 60_000;

/// 心思的状态。
#[derive(Debug, Clone)]
pub struct Mind {
    reminders: Vec<Reminder>,
    last_fired: Vec<(String, UnixMs)>,
    daily_fired: Vec<(String, LocalDay)>,
    once_done: Vec<String>,
    last_said: Option<UnixMs>,
    last_beg: Option<UnixMs>,
    water_mark: Option<UnixMs>,
    /// 今天说过早上好了。
    morning_done: Option<LocalDay>,
}

/// 一拍里心思需要知道的现状。
#[derive(Debug, Clone)]
pub struct MindContext {
    pub now: UnixMs,
    pub day: LocalDay,
    /// 自本地零点起的秒数。
    pub local: LocalTime,
    /// 主人此刻在不在。
    pub presence: Presence,
    pub needs: Needs,
}

impl Default for Mind {
    fn default() -> Self {
        Self::new()
    }
}

impl Mind {
    pub fn new() -> Mind {
        Mind {
            reminders: Vec::new(),
            last_fired: Vec::new(),
            daily_fired: Vec::new(),
            once_done: Vec::new(),
            last_said: None,
            last_beg: None,
            water_mark: None,
            morning_done: None,
        }
    }

    /// 换掉手动设的定时提醒。已经不在表里的，上次触发的时刻跟着丢掉：大模型会隔三差五
    /// 加一条，删掉的那些要是还留着，这张表只增不减。
    pub fn set_reminders(&mut self, reminders: Vec<Reminder>) {
        self.last_fired
            .retain(|(fired, _)| reminders.iter().any(|r| r.id == *fired));
        self.daily_fired
            .retain(|(fired, _)| reminders.iter().any(|r| r.id == *fired));
        self.once_done
            .retain(|done_id| reminders.iter().any(|r| r.id == *done_id));
        self.reminders = reminders;
    }

    /// 上次说喝水提醒的时刻与今天说没说过早上好。存档时带走，换版本重启这类短暂的离开
    /// 不会一上来就催；离线久了由 `back_from_sleep` 把它清掉。
    pub fn marks(&self) -> (Option<UnixMs>, Option<LocalDay>) {
        (self.water_mark, self.morning_done)
    }

    pub fn restore(&mut self, water_mark: Option<UnixMs>, morning_done: Option<LocalDay>) {
        self.water_mark = water_mark;
        self.morning_done = morning_done;
    }

    /// 猫睡了一觉醒来，比如实例重启后补算离线时间。睡够一个喝水间隔就忘掉上次的提醒，
    /// 从主人回来的那一刻重新起算，存档里前天的旧账不该一开机就拿出来催。
    pub fn back_from_sleep(&mut self, slept_ms: u64) {
        if slept_ms >= WATER_EVERY_MS {
            self.water_mark = None;
        }
    }

    /// 看一拍。最多说一句；返回 None 表示这一拍没什么要说的。
    pub fn observe(&mut self, ctx: &MindContext, signals: &[Signal]) -> Option<Say> {
        // 猫自己憋不住的事不等冷静期。
        if ctx.presence == Presence::Active
            && let Some(say) = self.begging(ctx)
        {
            return Some(say);
        }
        if self.on_cooldown(ctx.now) {
            return None;
        }
        let now = ctx.now;
        // 信号优先：这些是对刚发生的事的反应，过时不候。开机信号除外：早上好交给下面
        // “第一次照面”那条规则说，同一句话只留一个出处，才管得住一天一次、主人不在不说。
        for signal in signals {
            match signal {
                Signal::Resumed { slept_ms } if *slept_ms >= RESUME_MIN_MS => {
                    let reason = Reason::Resumed {
                        minutes: slept_ms / 60_000,
                    };
                    return Some(self.plain("", 5000, now, reason));
                }
                Signal::Returned(away) => {
                    let gone = away.back.0.saturating_sub(away.left.0);
                    if gone < AWAY_MIN_MS {
                        continue;
                    }
                    let secs = ctx.local.0;
                    let back = if in_window(secs, LUNCH) && gone <= MEAL_MAX_MS {
                        Back::Lunch
                    } else if in_window(secs, DINNER) && gone <= MEAL_MAX_MS {
                        Back::Dinner
                    } else if gone >= LONG_AWAY_MS {
                        Back::Long
                    } else {
                        Back::Short
                    };
                    let reason = Reason::Returned {
                        minutes: gone / 60_000,
                        back,
                    };
                    return Some(self.plain("", 5000, now, reason));
                }
                Signal::WorkStreak(minutes)
                    if *minutes >= STRETCH_AT_MINUTES && *minutes % STRETCH_AT_MINUTES == 0 =>
                {
                    self.last_said = Some(now);
                    return Some(Say {
                        text: String::new(),
                        ms: 5000,
                        with: Some(Action::Stretch),
                        reason: Reason::WorkStreak { minutes: *minutes },
                    });
                }
                _ => {}
            }
        }
        // 没有信号时按时间提醒，而且只在主人在的时候说。
        if ctx.presence != Presence::Active {
            return None;
        }
        // 刚开始计时的时候不催，从现在起算一个间隔。
        // 存档里的时刻比现在的墙钟还晚：两次启动之间系统时间被回拨过，那一刻不会再到了。
        // 不清掉的话提醒要等墙钟重新走回那个时刻才响，回拨几天就哑几天。
        if self.water_mark.is_some_and(|mark| mark > now) {
            self.water_mark = None;
        }
        if self.water_mark.is_none() {
            self.water_mark = Some(now);
        }
        // 一天的第一次照面说早上好，电脑重启后主人露面的第一拍也从这里说。半夜不说。
        // 它排在喝水提醒前面，因为那句本来就带着喝水。
        if self.morning_done != Some(ctx.day) && in_window(ctx.local.0, MORNING) {
            return self.greet_morning(ctx);
        }
        for i in 0..self.reminders.len() {
            let sched = self.reminders[i].schedule();
            let id = self.reminders[i].id.clone();
            let text = self.reminders[i].text.clone();
            match sched {
                ReminderSchedule::Interval {
                    every_ms,
                    from_secs,
                    to_secs,
                } => {
                    if every_ms == 0 || !in_window(ctx.local.0, (from_secs, to_secs)) {
                        continue;
                    }
                    let due = self
                        .last_fired
                        .iter()
                        .find(|(fid, _)| *fid == id)
                        .map(|(_, at)| now.0.saturating_sub(at.0) >= every_ms)
                        .unwrap_or(true);
                    if due {
                        self.mark(&id, now);
                        return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                    }
                }
                ReminderSchedule::Daily { at_secs } => {
                    let seen = self
                        .daily_fired
                        .iter()
                        .find(|(fid, _)| *fid == id)
                        .map(|(_, d)| *d);
                    if seen == Some(ctx.day) || ctx.local.0 < at_secs {
                        continue;
                    }
                    if seen.is_none() && ctx.local.0 >= at_secs.saturating_add(DAILY_GRACE_SECS) {
                        self.mark_daily(&id, ctx.day);
                        continue;
                    }
                    self.mark_daily(&id, ctx.day);
                    return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                }
                ReminderSchedule::Once { at_unix_ms, done } => {
                    if done || at_unix_ms == 0 || self.once_done.iter().any(|d| d == &id) {
                        continue;
                    }
                    if now.0 >= at_unix_ms {
                        self.once_done.push(id.clone());
                        self.reminders[i].from_secs = 1;
                        return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                    }
                }
            }
        }
        if self.water_due(now) {
            self.water_mark = Some(now);
            self.last_said = Some(now);
            return Some(Say {
                text: String::new(),
                ms: 5000,
                // 提醒主人喝水时，猫自己也去喝一口。
                with: Some(Action::Drink),
                reason: Reason::Water,
            });
        }
        None
    }

    /// 说一句不带动作的话，并记下说话的时刻。
    fn plain(&mut self, text: &str, ms: u64, now: UnixMs, reason: Reason) -> Say {
        self.last_said = Some(now);
        Say {
            text: text.to_string(),
            ms,
            with: None,
            reason,
        }
    }

    fn water_due(&self, now: UnixMs) -> bool {
        match self.water_mark {
            None => true,
            Some(mark) => now.0.saturating_sub(mark.0) >= WATER_EVERY_MS,
        }
    }

    fn greet_morning(&mut self, ctx: &MindContext) -> Option<Say> {
        self.morning_done = Some(ctx.day);
        self.last_said = Some(ctx.now);
        Some(Say {
            text: String::new(),
            ms: 5000,
            with: None,
            reason: Reason::Morning,
        })
    }

    /// 猫自己的需要：饿了渴了找人。比冷静期优先，但自己也有间隔。
    fn begging(&mut self, ctx: &MindContext) -> Option<Say> {
        let needs = ctx.needs;
        let reason = if needs.hunger >= 70.0 {
            Reason::Hungry
        } else if needs.thirst >= 75.0 {
            Reason::Thirsty
        } else {
            return None;
        };
        let due = self
            .last_beg
            .map(|at| ctx.now.0.saturating_sub(at.0) >= BEG_EVERY_MS)
            .unwrap_or(true);
        if !due {
            return None;
        }
        self.last_beg = Some(ctx.now);
        self.last_said = Some(ctx.now);
        Some(Say {
            text: String::new(),
            ms: 5000,
            with: None,
            reason,
        })
    }

    fn on_cooldown(&self, now: UnixMs) -> bool {
        self.last_said
            .is_some_and(|at| now.0.saturating_sub(at.0) < MIN_GAP_MS)
    }

    fn mark(&mut self, id: &str, now: UnixMs) {
        if let Some(slot) = self.last_fired.iter_mut().find(|(fired, _)| fired == id) {
            slot.1 = now;
        } else {
            self.last_fired.push((id.to_string(), now));
        }
    }

    fn mark_daily(&mut self, id: &str, day: LocalDay) {
        if let Some(slot) = self.daily_fired.iter_mut().find(|(fired, _)| fired == id) {
            slot.1 = day;
        } else {
            self.daily_fired.push((id.to_string(), day));
        }
    }
}

fn in_window(secs: u32, window: (u32, u32)) -> bool {
    if window.0 == window.1 {
        return true;
    }
    if window.0 < window.1 {
        (window.0..window.1).contains(&secs)
    } else {
        secs >= window.0 || secs < window.1
    }
}

#[cfg(test)]
mod tests;
