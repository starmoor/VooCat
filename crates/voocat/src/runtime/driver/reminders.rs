//! 运行时提醒气泡队列、确认回写、隐私/聊天让位恢复、主动关怀轮询与多实例重载广播。
//! 子模块导航：领养纪念日/节假日彩蛋与久坐深夜关怀接线 `care`。

use std::thread;

use whisker_core::{
    behavior::SpeechKind,
    time::{MonoMs, local_parts},
};

use super::*;
use crate::commands::control::{ReloadStatus, notify_reload};
use crate::runtime::peers::PEER_STALE_MS;

#[path = "care.rs"]
mod care;

/// 等待展示或被临时让位挂起的提醒气泡条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct PendingReminder {
    pub id: String,
    pub text: String,
    pub ms: u64,
    pub fired_persisted: bool,
}

impl App {
    /// 当前气泡是否处于 `AckRequired` 常驻确认档位。
    pub(super) fn has_ack_required_bubble(&self, now: MonoMs) -> bool {
        matches!(
            self.world.speech_bubble(now),
            Some((_, SpeechKind::AckRequired))
        )
    }

    /// 当某条提醒本次不展示时，若 `World` 侧已误挂它的气泡，恢复活跃提醒或清理。
    pub(super) fn restore_or_clear_misshown_reminder(&mut self, id: &str, now: MonoMs) {
        if self.active_reminder.as_ref().is_some_and(|r| r.id == id)
            || self.world.bubble_reminder_id(now) != Some(id)
        {
            return;
        }
        if let Some(active) = self.active_reminder.as_ref() {
            self.world
                .say_reminder(active.id.clone(), active.text.clone(), now);
        } else {
            self.world.dismiss_bubble();
        }
    }

    /// 实际挂出一条提醒气泡，并在首次展示时落盘一次触发基线（暂存恢复不重复写）。
    fn show_pending_reminder(&mut self, mut item: PendingReminder, now: MonoMs) {
        if !item.fired_persisted {
            self.persist_reminder_fired(&item.id);
            item.fired_persisted = true;
        }
        self.world
            .say_reminder(item.id.clone(), item.text.clone(), now);
        self.active_reminder = Some(item);
    }

    /// 展示提醒或排队：若当前无活跃提醒、无其他 `AckRequired` 且未被门控拦截，立即挂常驻确认气泡；否则入队。
    pub(in crate::runtime) fn queue_or_show_reminder(
        &mut self,
        id: String,
        text: String,
        ms: u64,
    ) -> bool {
        let now = self.clock.mono();
        if self.active_reminder.as_ref().is_some_and(|r| r.id == id) {
            return false;
        }
        if self.pending_reminders.iter().any(|p| p.id == id) {
            self.restore_or_clear_misshown_reminder(&id, now);
            return false;
        }
        let has_other_ack = self.has_ack_required_bubble(now)
            && self.world.bubble_reminder_id(now) != Some(id.as_str());
        if self.quick_chat_blocked() || self.active_reminder.is_some() || has_other_ack {
            self.pending_reminders.push_back(PendingReminder {
                id: id.clone(),
                text,
                ms: ms.max(5000),
                fired_persisted: false,
            });
            self.restore_or_clear_misshown_reminder(&id, now);
            return false;
        }
        self.show_pending_reminder(
            PendingReminder {
                id,
                text,
                ms: ms.max(5000),
                fired_persisted: false,
            },
            now,
        );
        true
    }

    /// 收到 `Event::BubbleAck` 后收口活跃提醒：仅当被关掉的气泡 `reminder_id` 匹配活跃提醒时才消费落盘。
    pub(in crate::runtime) fn on_bubble_ack(&mut self, acked_id: Option<&str>) {
        let matched = acked_id.is_some_and(|id| {
            self.active_reminder
                .as_ref()
                .is_some_and(|active| active.id == id)
        });
        if matched {
            if let Some(active) = self.active_reminder.take() {
                let id = active.id;
                let unix = self.clock.unix();
                let day = local_parts(unix, self.local_offset(self.clock.mono())).0;
                self.world.ack_reminder(&id, unix, day);
                if let Some(worker) = self.worker.as_ref() {
                    if !worker.ack_reminder(self.reminders_path.clone(), id.clone(), unix.0, day) {
                        self.logger
                            .warn("reminder", &format!("后台线程不在，提醒 {id} 确认未落盘"));
                    }
                } else {
                    self.logger
                        .warn("reminder", &format!("无后台线程，提醒 {id} 确认未落盘"));
                }
            }
            self.maybe_restore_pending_reminder();
            return;
        }
        // 非匹配确认（如番茄钟等非提醒 AckRequired）：保留 active_reminder；若气泡已空则立即补挂回。
        let now = self.clock.mono();
        if let Some(active) = self.active_reminder.as_ref() {
            if !self.quick_chat_blocked() && self.world.speech(now).is_none() {
                self.world
                    .say_reminder(active.id.clone(), active.text.clone(), now);
            }
        } else {
            self.maybe_restore_pending_reminder();
        }
    }

    /// 把当前未确认的提醒气泡暂存回队首，直接使用缓存文案，仅在当前气泡确属该提醒时才收起。
    pub(in crate::runtime) fn park_active_reminder(&mut self) {
        let Some(active) = self.active_reminder.take() else {
            return;
        };
        let now = self.clock.mono();
        let id = active.id.clone();
        if !active.text.is_empty() && !self.pending_reminders.iter().any(|p| p.id == id) {
            self.pending_reminders.push_front(active);
        }
        if self.world.bubble_reminder_id(now) == Some(id.as_str()) {
            self.world.dismiss_bubble();
        }
    }

    /// 当门控解除、无活跃提醒且气泡为空时，自动恢复队首挂起的提醒，并在空闲间隙轮询纪念日/久坐关怀。
    pub(in crate::runtime) fn maybe_restore_pending_reminder(&mut self) {
        let now = self.clock.mono();
        if self.quick_chat_blocked()
            || self.active_reminder.is_some()
            || self.world.speech(now).is_some()
        {
            return;
        }
        if let Some(next) = self.pending_reminders.pop_front() {
            self.show_pending_reminder(next, now);
            return;
        }
        self.poll_care_nudges();
    }

    /// 持久化提醒已触发基线（用于间隔/每天定点跨重启防重），并顺带触发 7 天清理。
    pub(in crate::runtime) fn persist_reminder_fired(&mut self, id: &str) {
        let unix = self.clock.unix();
        let day = local_parts(unix, self.local_offset(self.clock.mono())).0;
        self.world.mark_reminder_fired(id, unix, day);
        if let Some(worker) = self.worker.as_ref() {
            let _ = worker.mark_reminder_fired(
                self.reminders_path.clone(),
                id.to_string(),
                unix.0,
                day,
                unix.0,
            );
        }
    }

    /// 稍后提醒当前活跃提醒：收起常驻气泡、同步 `Mind` 待确认状态并派发后台写盘。
    pub(in crate::runtime) fn snooze_active_reminder(&mut self, snooze_ms: u64) -> bool {
        if snooze_ms == 0 {
            return false;
        }
        let Some(active) = self.active_reminder.take() else {
            return false;
        };
        let now_mono = self.clock.mono();
        let snooze_until_ms = self.clock.unix().0.saturating_add(snooze_ms);
        if self.world.bubble_reminder_id(now_mono) == Some(active.id.as_str()) {
            self.world.dismiss_bubble();
        }
        self.world.snooze_reminder(&active.id, snooze_until_ms);
        if let Some(worker) = self.worker.as_ref() {
            if !worker.snooze_reminder(
                self.reminders_path.clone(),
                active.id.clone(),
                snooze_until_ms,
            ) {
                self.logger.warn(
                    "reminder",
                    &format!("后台线程不在，提醒 {} 稍后提醒未落盘", active.id),
                );
            }
        } else {
            self.logger.warn(
                "reminder",
                &format!("无后台线程，提醒 {} 稍后提醒未落盘", active.id),
            );
        }
        self.maybe_restore_pending_reminder();
        true
    }

    /// 后台稍后提醒落盘完成后的主循环收尾：重读提醒表并广播给其他存活实例。
    pub(in crate::runtime) fn on_reminder_snoozed(
        &mut self,
        id: String,
        changed: bool,
        result: Result<(), String>,
    ) {
        match result {
            Ok(()) if changed => match self.reload_reminders() {
                Ok(()) => {
                    self.broadcast_reload_reminders();
                    self.logger
                        .info("reminder", &format!("提醒 {id} 已稍后提醒并重读提醒表"));
                }
                Err(e) => {
                    self.logger.warn(
                        "reminder",
                        &format!("提醒 {id} 稍后提醒已落盘但重读失败：{e}"),
                    );
                }
            },
            Ok(()) => {}
            Err(e) => {
                self.logger
                    .warn("reminder", &format!("提醒 {id} 稍后提醒落盘失败：{e}"));
            }
        }
    }

    /// 异步非阻塞通知其他存活实例重读提醒表（跳过自己，忽略未运行）。
    pub(in crate::runtime) fn broadcast_reload_reminders(&self) {
        #[cfg(test)]
        RELOAD_BROADCASTS.with(|c| c.set(c.get() + 1));
        let peers_dir = self.dirs.shared_dir().join("peers");
        let peers: Vec<String> =
            crate::runtime::fresh_peer_ids(&peers_dir, self.clock.unix().0, PEER_STALE_MS)
                .into_iter()
                .filter(|id| id != &self.id)
                .collect();
        if peers.is_empty() {
            return;
        }
        let _ = thread::Builder::new()
            .name("voocat-rem-bcast".into())
            .spawn(move || {
                for peer_id in peers {
                    if let ReloadStatus::NotRunning = notify_reload(&peer_id, "reload-reminders") {
                        continue;
                    }
                }
            });
    }
    #[cfg(test)]
    pub(in crate::runtime) fn take_reload_broadcasts(&self) -> usize {
        RELOAD_BROADCASTS.with(|c| c.replace(0))
    }
}

#[cfg(test)]
thread_local! {
    static RELOAD_BROADCASTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
