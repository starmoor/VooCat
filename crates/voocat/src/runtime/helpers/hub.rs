//! 传感器中枢命名锁竞选、使用记录清理与提醒摘要同步辅助。

use super::super::*;
use super::local_day;

impl App {
    /// 抢传感器中枢命名锁：抢到后打开使用记录并攥住锁直到退出；中枢退出时由别的实例自动接任。
    /// 记录目录打不开时立刻放锁，让别的实例有机会接手。
    pub(in crate::runtime) fn try_become_hub(&mut self, takeover: bool) -> bool {
        if self.usage_lock.is_some() {
            self.world.set_reminders_enabled(true);
            return true;
        }
        match self.platform.try_lock(USAGE_HUB_LOCK) {
            Ok(Some(lock)) => {
                match crate::usage_log::UsageLog::open(self.dirs.shared_dir().join("usage")) {
                    Ok(log) => {
                        let cutoff = local_day(
                            self.platform.as_ref(),
                            whisker_core::time::UnixMs(
                                self.clock
                                    .unix()
                                    .0
                                    .saturating_sub(RETENTION_DAYS * 86_400_000),
                            ),
                        );
                        if let Err(e) = log.prune_before(cutoff) {
                            self.logger.warn("run", &format!("清理旧使用记录失败：{e}"));
                        }
                        if takeover {
                            self.logger
                                .info("run", "接任传感器中枢，开始负责记录使用时间");
                        } else {
                            self.logger.info("run", "本实例负责记录使用时间");
                        }
                        self.usage_lock = Some(lock);
                        self.usage_log = Some(log);
                        self.hub_retry_ms = HUB_ELECT_MS;
                        self.world.set_reminders_enabled(true);
                        if takeover && let Err(e) = self.reload_reminders() {
                            self.logger
                                .warn("run", &format!("接任中枢后重读提醒表失败：{e}"));
                        }
                        true
                    }
                    Err(e) => {
                        self.logger.warn("run", &format!("使用记录目录打不开：{e}"));
                        drop(lock);
                        self.world.set_reminders_enabled(false);
                        self.hub_retry_ms =
                            self.hub_retry_ms.saturating_mul(2).min(HUB_ELECT_MAX_MS);
                        false
                    }
                }
            }
            Ok(None) => {
                self.world.set_reminders_enabled(false);
                if !takeover {
                    self.logger
                        .info("run", "使用记录由别的实例负责写，本实例只算不写");
                }
                self.hub_retry_ms = HUB_ELECT_MS;
                false
            }
            Err(e) => {
                self.world.set_reminders_enabled(false);
                if !takeover {
                    self.logger
                        .warn("run", &format!("抢不到记录使用时间的锁：{e}"));
                }
                self.hub_retry_ms = self.hub_retry_ms.saturating_mul(2).min(HUB_ELECT_MAX_MS);
                false
            }
        }
    }

    /// 按给定提醒条目刷新大模型上下文中的待触发提醒摘要。
    pub(in crate::runtime) fn sync_reminders_summary(
        &mut self,
        entries: &[crate::reminders::ReminderEntry],
    ) {
        if self.brain.is_none() {
            return;
        }
        let now_ms = self.clock.unix().0;
        let offset_secs = self.local_offset(self.clock.mono());
        let summary = context::format_reminders_summary(
            entries,
            now_ms,
            offset_secs,
            context::REMINDERS_SUMMARY_LIMIT,
        );
        if let Some(brain) = self.brain.as_mut() {
            brain.set_reminders_summary(summary);
        }
    }

    /// 从磁盘重读提醒表并刷新大模型上下文中的待触发提醒摘要（读取失败时保留旧值）。
    pub(in crate::runtime) fn refresh_reminders_summary(&mut self) {
        if self.brain.is_none() {
            return;
        }
        match crate::reminders::load(&self.reminders_path) {
            Ok(entries) => self.sync_reminders_summary(&entries),
            Err(e) => self
                .logger
                .warn("reminder", &format!("刷新提醒摘要失败，沿用旧值：{e}")),
        }
    }
}
