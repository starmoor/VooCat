//! 心思的手动定时提醒状态同步、确认/稍后状态更新与每拍触发调度。

use crate::time::{LocalDay, UnixMs};

use super::{
    Mind, MindContext, Reason, Reminder, ReminderSchedule, Say, in_window,
    reminder::{DAILY_GRACE_SECS, ONCE_CATCHUP_GRACE_MS},
};

impl Mind {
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
        let prev = &self.reminders;
        self.once_done.retain(|done_id| {
            reminders.iter().any(|r| {
                if r.id != *done_id {
                    return false;
                }
                // 同 id 单次提醒改期为未完成的新时刻时清除旧去重；同时间旧快照仍保留。
                if let ReminderSchedule::Once {
                    at_unix_ms: new_at,
                    done: false,
                } = r.schedule()
                    && prev.iter().any(|old| {
                        old.id == *done_id
                            && matches!(
                                old.schedule(),
                                ReminderSchedule::Once { at_unix_ms, .. } if at_unix_ms != new_at
                            )
                    })
                {
                    return false;
                }
                true
            })
        });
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
            self.once_done.retain(|did| did != id);
        }
    }

    /// 检查手动定时提醒表，返回本拍最先到点的一条提醒发言意图。
    pub(super) fn check_reminders(&mut self, ctx: &MindContext) -> Option<Say> {
        if !self.reminders_enabled {
            return None;
        }
        let now = ctx.now;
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
                    if seen.is_none() && ctx.local.0 >= at_secs.saturating_add(DAILY_GRACE_SECS) {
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
                    if let Some(until) = snooze_due {
                        self.pending_snooze.push((id.clone(), until));
                    } else if now.0 < at_unix_ms {
                        continue;
                    } else if now.0.saturating_sub(at_unix_ms) > ONCE_CATCHUP_GRACE_MS {
                        // 超过陈年补弹宽限：仅本会话静默跳过，不改写或删除盘上记录。
                        self.once_done.push(id);
                        continue;
                    }
                    // 仅加入会话级待确认集合防重弹；真正落盘 `once:done` 留到用户点击「知道了」。
                    self.pending_once.push(id.clone());
                    return Some(self.plain(&text, 6000, now, Reason::Reminder { id }));
                }
            }
        }
        None
    }

    pub(super) fn mark(&mut self, id: &str, now: UnixMs) {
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
