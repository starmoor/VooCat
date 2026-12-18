//! 运行时提醒气泡队列、确认回写、隐私/聊天让位恢复与多实例重载广播。

use std::thread;

use whisker_core::time::local_parts;

use super::*;
use crate::commands::control::{ReloadStatus, notify_reload};
use crate::runtime::peers::PEER_STALE_MS;

/// 等待展示或被临时让位挂起的提醒气泡条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct PendingReminder {
    pub id: String,
    pub text: String,
    pub ms: u64,
}

impl App {
    /// 展示提醒或排队：若当前无活跃提醒且未被隐私/开箱/离场拦截，立即挂常驻确认气泡；否则入队。
    pub(in crate::runtime) fn queue_or_show_reminder(
        &mut self,
        id: String,
        text: String,
        ms: u64,
    ) -> bool {
        if self.active_reminder_id.as_deref() == Some(id.as_str())
            || self.pending_reminders.iter().any(|p| p.id == id)
        {
            return false;
        }
        if self.quick_chat_blocked() || self.active_reminder_id.is_some() {
            self.pending_reminders.push_back(PendingReminder {
                id,
                text,
                ms: ms.max(5000),
            });
            return false;
        }
        self.active_reminder_id = Some(id.clone());
        self.world.say_reminder(id, text, self.clock.mono());
        true
    }

    /// 收到 `Event::BubbleAck` 后收口活跃提醒：仅处理绑定提醒 ID 的气泡，避免误伤番茄钟等确认气泡。
    pub(in crate::runtime) fn on_bubble_ack(&mut self) {
        let Some(id) = self.active_reminder_id.take() else {
            return;
        };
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
        self.maybe_restore_pending_reminder();
    }

    /// 把当前未确认的提醒气泡暂存回队首，避免被快捷聊天或隐私遮罩顶掉后丢失。
    pub(in crate::runtime) fn park_active_reminder(&mut self) {
        let Some(id) = self.active_reminder_id.take() else {
            return;
        };
        let now = self.clock.mono();
        let text = self
            .world
            .speech(now)
            .map(str::to_string)
            .unwrap_or_default();
        if !text.is_empty() && !self.pending_reminders.iter().any(|p| p.id == id) {
            self.pending_reminders.push_front(PendingReminder {
                id,
                text,
                ms: 10_000,
            });
        }
        self.world.dismiss_bubble();
    }

    /// 当门控解除、无活跃提醒且气泡为空时，自动恢复队首挂起的提醒。
    pub(in crate::runtime) fn maybe_restore_pending_reminder(&mut self) {
        if self.quick_chat_blocked()
            || self.active_reminder_id.is_some()
            || self.world.speech(self.clock.mono()).is_some()
        {
            return;
        }
        if let Some(next) = self.pending_reminders.pop_front() {
            self.active_reminder_id = Some(next.id.clone());
            self.world
                .say_reminder(next.id, next.text, self.clock.mono());
        }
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

    /// 异步非阻塞通知其他存活实例重读提醒表（跳过自己，忽略未运行）。
    pub(in crate::runtime) fn broadcast_reload_reminders(&self) {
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
}
