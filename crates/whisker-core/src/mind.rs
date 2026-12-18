//! 心思：规则版的提醒与问候。看信号、时间与数值，决定要不要叫醒猫、想说哪一类话。
//! 话本身不在这里。内核只交出说话意图 `Effect::Speak`，带着原因，话由运行时去问 mod 的 speech 钩子，
//! 默认台词在随程序一起发的内置 mod 里。停掉那个 mod，猫就只剩动作。手动提醒的文字是主人写的，随意图一起交出去。
//! 配了大模型时由它接着换说法，内核不知道有没有大模型。
//! 子模块导航：说话意图与原因枚举见 `mind/reason.rs`，提醒调度见 `mind/reminder.rs`，单测见 `mind/tests.rs`。

use crate::{
    perceive::{Presence, Signal},
    stats::{Action, Needs},
    time::{LocalDay, LocalTime, UnixMs},
};

mod reason;
mod reminder;
pub use reason::{Back, FLAVOR_COUNT, FlavorReason, Reason, Say, SpeakTier};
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

    /// 设置本实例是否触发手动定时提醒（非中枢实例设为 `false`，避免多猫齐响）。
    pub fn set_reminders_enabled(&mut self, enabled: bool) {
        self.reminders_enabled = enabled;
    }

    pub fn reminders_enabled(&self) -> bool {
        self.reminders_enabled
    }

    /// 换掉手动设的定时提醒。已经不在表里的，上次触发的时刻跟着丢掉：大模型会隔三差五
    /// 加一条，删掉的那些要是还留着，这张表只增不减。同时吸收盘上带来的持久化触发基线。
    pub fn set_reminders(&mut self, reminders: Vec<Reminder>) {
        self.last_fired
            .retain(|(fired, _)| reminders.iter().any(|r| r.id == *fired));
        self.daily_fired
            .retain(|(fired, _)| reminders.iter().any(|r| r.id == *fired));
        self.once_done
            .retain(|done_id| reminders.iter().any(|r| r.id == *done_id));
        self.pending_once
            .retain(|pid| reminders.iter().any(|r| r.id == *pid));
        // 仅当盘上仍保留相同 `snooze_until_ms` 时沿用待确认记录；更新或清除后同步刷新。
        self.pending_snooze.retain(|(pid, until)| {
            reminders
                .iter()
                .any(|r| r.id == *pid && r.snooze_until_ms == Some(*until))
        });
        for r in &reminders {
            if let Some(ms) = r.last_fired_ms {
                match self.last_fired.iter_mut().find(|(id, _)| id == &r.id) {
                    Some(slot) if ms > slot.1.0 => slot.1 = UnixMs(ms),
                    Some(_) => {}
                    None => self.last_fired.push((r.id.clone(), UnixMs(ms))),
                }
            }
            if let Some(day) = r.last_fired_day {
                match self.daily_fired.iter_mut().find(|(id, _)| id == &r.id) {
                    Some(slot) if day > slot.1 => slot.1 = day,
                    Some(_) => {}
                    None => self.daily_fired.push((r.id.clone(), day)),
                }
            }
            if matches!(r.schedule(), ReminderSchedule::Once { done: true, .. }) {
                self.pending_once.retain(|pid| pid != &r.id);
                if !self.once_done.iter().any(|d| d == &r.id) {
                    self.once_done.push(r.id.clone());
                }
            }
        }
        self.reminders = reminders;
    }

    /// 标记指定提醒已被用户点击「知道了」确认完成；单次提醒仅在此刻才标 `done`，并清除稍后提醒。
    pub fn ack_reminder(&mut self, id: &str, now: UnixMs, day: LocalDay) {
        self.pending_once.retain(|pid| pid != id);
        let Some(r) = self.reminders.iter_mut().find(|r| r.id == id) else {
            self.pending_snooze.retain(|(pid, _)| pid != id);
            return;
        };
        // 保留已确认的 `(id, until)` 直到 `set_reminders` 见到盘上值清除或更新，防止异步落盘前的旧快照重弹。
        if let Some(until) = r.snooze_until_ms.take()
            && until > 0
            && !self
                .pending_snooze
                .iter()
                .any(|(pid, u)| pid == id && *u == until)
        {
            self.pending_snooze.push((id.to_string(), until));
        }
        match r.schedule() {
            ReminderSchedule::Once { .. } => {
                r.from_secs = 1;
                if !self.once_done.iter().any(|d| d == id) {
                    self.once_done.push(id.to_string());
                }
            }
            ReminderSchedule::Interval { .. } => {
                r.last_fired_ms = Some(now.0);
                self.mark(id, now);
            }
            ReminderSchedule::Daily { .. } => {
                r.last_fired_day = Some(day);
                self.mark_daily(id, day);
            }
        }
    }

    /// 同步一次提醒触发基线（如外部重载/测试用）。
    pub fn mark_reminder_fired(&mut self, id: &str, now: UnixMs, day: LocalDay) {
        self.mark(id, now);
        self.mark_daily(id, day);
    }

    /// 同步稍后提醒截止时刻并清理当前会话待确认去重，确保到达新时刻后能在同会话内再次触发。
    pub fn snooze_reminder(&mut self, id: &str, snooze_until_ms: u64) {
        if snooze_until_ms == 0 {
            return;
        }
        self.pending_once.retain(|pid| pid != id);
        self.pending_snooze.retain(|(pid, _)| pid != id);
        if let Some(r) = self.reminders.iter_mut().find(|r| r.id == id)
            && !matches!(r.schedule(), ReminderSchedule::Once { done: true, .. })
        {
            r.snooze_until_ms = Some(snooze_until_ms);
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
        if self.reminders_enabled {
            for i in 0..self.reminders.len() {
                if !self.reminders[i].enabled {
                    continue;
                }
                let snooze = self.reminders[i].snooze_until_ms.filter(|&u| u > 0);
                if snooze.is_some_and(|until| now.0 < until) {
                    continue;
                }
                let sched = self.reminders[i].schedule();
                let id = self.reminders[i].id.clone();
                let text = self.reminders[i].text.clone();
                let matches_day = self.reminders[i].matches_weekday(ctx.day.weekday());
                let snooze_due = snooze.filter(|until| {
                    now.0 >= *until
                        && !self
                            .pending_snooze
                            .iter()
                            .any(|(pid, u)| pid == &id && u == until)
                });
                match sched {
                    ReminderSchedule::Interval {
                        every_ms,
                        from_secs,
                        to_secs,
                    } => {
                        if every_ms == 0 {
                            continue;
                        }
                        if let Some(until) = snooze_due {
                            self.pending_snooze.push((id.clone(), until));
                            self.mark(&id, now);
                            return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                        }
                        if !in_window(ctx.local.0, (from_secs, to_secs)) {
                            continue;
                        }
                        let last = self
                            .last_fired
                            .iter()
                            .find(|(fid, _)| *fid == id)
                            .map(|(_, at)| *at);
                        // 首次启动无基线，或系统时钟回拨（last > now）：以 now 起算下一个间隔，不一开机即响。
                        let Some(at) = last.filter(|at| *at <= now) else {
                            self.mark(&id, now);
                            continue;
                        };
                        if now.0.saturating_sub(at.0) >= every_ms {
                            self.mark(&id, now);
                            return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                        }
                    }
                    ReminderSchedule::Daily { at_secs } => {
                        if let Some(until) = snooze_due {
                            self.pending_snooze.push((id.clone(), until));
                            if ctx.local.0 >= at_secs {
                                self.mark_daily(&id, ctx.day);
                            }
                            return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                        }
                        if !matches_day {
                            continue;
                        }
                        let seen = self
                            .daily_fired
                            .iter()
                            .find(|(fid, _)| *fid == id)
                            .map(|(_, d)| *d);
                        if seen == Some(ctx.day) || ctx.local.0 < at_secs {
                            continue;
                        }
                        if seen.is_none() && ctx.local.0 >= at_secs.saturating_add(DAILY_GRACE_SECS)
                        {
                            self.mark_daily(&id, ctx.day);
                            continue;
                        }
                        self.mark_daily(&id, ctx.day);
                        return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                    }
                    ReminderSchedule::Once { at_unix_ms, done } => {
                        if done
                            || at_unix_ms == 0
                            || self.once_done.iter().any(|d| d == &id)
                            || self.pending_once.iter().any(|d| d == &id)
                        {
                            continue;
                        }
                        if snooze_due.is_some() || now.0 >= at_unix_ms {
                            if let Some(until) = snooze_due {
                                self.pending_snooze.push((id.clone(), until));
                            }
                            // 仅加入会话级待确认集合防重弹；真正落盘 `once:done` 留到用户点击「知道了」。
                            self.pending_once.push(id.clone());
                            return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                        }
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
