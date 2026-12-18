//! 心思：规则版的提醒与问候。看信号、时间与数值，决定要不要叫醒猫、想说哪一类话。
//! 话本身不在这里。内核只交出说话意图 `Effect::Speak`，带着原因，话由运行时去问 mod 的 speech 钩子，
//! 默认台词在随程序一起发的内置 mod 里。停掉那个 mod，猫就只剩动作。手动提醒的文字是主人写的，随意图一起交出去。
//! 配了大模型时由它接着换说法，内核不知道有没有大模型。
//! 子模块导航：说话意图与原因枚举见 `mind/reason.rs`，提醒数据结构见 `mind/reminder.rs`，提醒状态与调度见 `mind/schedule.rs`，单测见 `mind/tests.rs`。

use crate::{
    perceive::{Presence, Signal},
    stats::{Action, Needs},
    time::{LocalDay, LocalTime, UnixMs},
};

mod reason;
mod reminder;
mod schedule;
pub use reason::{Back, FLAVOR_COUNT, FlavorReason, Reason, Say, SpeakTier};
pub use reminder::{ONCE_CATCHUP_GRACE_MS, Reminder, ReminderSchedule};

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
    /// 是否允许本实例触发手动定时提醒（多实例运行时仅中枢为 `true`）。
    reminders_enabled: bool,
    last_fired: Vec<(String, UnixMs)>,
    daily_fired: Vec<(String, LocalDay)>,
    once_done: Vec<String>,
    /// 本次会话已弹出、尚未收到用户确认的单次提醒（会话内防重弹，重启后可补弹）。
    pending_once: Vec<String>,
    /// 本次会话已到点弹出、尚未确认的稍后提醒 `(id, snooze_until_ms)`（防同会话重复补弹）。
    pending_snooze: Vec<(String, u64)>,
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
            reminders_enabled: true,
            last_fired: Vec::new(),
            daily_fired: Vec::new(),
            once_done: Vec::new(),
            pending_once: Vec::new(),
            pending_snooze: Vec::new(),
            last_said: None,
            last_beg: None,
            water_mark: None,
            morning_done: None,
        }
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
        if let Some(say) = self.check_reminders(ctx) {
            return Some(say);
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
