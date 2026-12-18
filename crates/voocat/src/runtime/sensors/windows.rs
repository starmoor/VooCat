//! 感知层的窗口快照与 100ms 快通道跟踪轮询辅助。

use std::io;

use whisker_core::{
    apps,
    event::Event,
    perceive::WindowInfo,
    terrain::{FAST_POLL_MS, TrackedWindow},
    time::MonoMs,
};

use super::{App, is_ignored_process};

impl App {
    /// 重置全部 100ms 快通道轮询时间戳（切换/重置目标窗或注入列表时调用）。
    pub(in crate::runtime) fn reset_fast_poll(&mut self) {
        self.last_fast_poll = None;
        self.last_extra_fast_poll.clear();
    }

    fn query_tracked_window(&mut self, events: &mut Vec<Event>, id: u64, mono: MonoMs) {
        let result = match &self.windows_override {
            Some(list) => Ok(list.iter().find(|w| w.id == id).map(|w| TrackedWindow {
                id: w.id,
                pid: w.pid,
                rect: w.rect,
                visible: true,
                minimized: w.minimized,
                cloaked: false,
            })),
            None => self.platform.window_rect(id),
        };
        match result {
            Ok(state) => {
                self.tracked_warned = false;
                events.push(Event::WindowTracked {
                    id,
                    state,
                    now: mono,
                });
            }
            Err(e) => {
                if !self.tracked_warned {
                    self.tracked_warned = true;
                    self.logger
                        .warn("run", &format!("查询跟踪窗口 {id} 失败，沿用上一状态：{e}"));
                }
            }
        }
    }

    /// 快通道 100ms 窗口查询：盯住 `tracked_window()` 及连穿窗群中的其余窗口，失败沿用旧态并只记一次告警。
    pub(super) fn poll_tracked_window(&mut self, events: &mut Vec<Event>, mono: MonoMs) {
        if self.windows_override.is_none() && self.pending_real_snapshot {
            return;
        }
        let ids = self.world.tracked_windows();
        let Some(&tracked_id) = ids.first() else {
            self.reset_fast_poll();
            return;
        };
        let due = self.last_fast_poll.is_none_or(|(last_id, last_mono)| {
            mono >= last_mono
                && (last_id != tracked_id || mono.0.saturating_sub(last_mono.0) >= FAST_POLL_MS)
        });
        if due {
            self.last_fast_poll = Some((tracked_id, mono));
            self.query_tracked_window(events, tracked_id, mono);
        }
        let extras = &ids[1..];
        if extras.is_empty() {
            self.last_extra_fast_poll.clear();
            return;
        }
        self.last_extra_fast_poll
            .retain(|(id, _)| extras.contains(id));
        for &extra_id in extras {
            let slot = self
                .last_extra_fast_poll
                .iter_mut()
                .find(|(id, _)| *id == extra_id);
            let extra_due = slot.as_ref().is_none_or(|(_, last_mono)| {
                mono >= *last_mono && mono.0.saturating_sub(last_mono.0) >= FAST_POLL_MS
            });
            if !extra_due {
                continue;
            }
            match slot {
                Some((_, last_mono)) => *last_mono = mono,
                None => self.last_extra_fast_poll.push((extra_id, mono)),
            }
            self.query_tracked_window(events, extra_id, mono);
        }
    }

    /// 可见窗口快照，顺带分好类、标出全屏的。枚举失败时把平台的错误原样交出去。
    pub(in crate::runtime) fn snapshot(&self) -> io::Result<Vec<WindowInfo>> {
        if let Some(list) = &self.windows_override {
            return Ok(list.clone());
        }
        let raw = self.platform.visible_windows()?;
        Ok(raw
            .iter()
            .filter(|w| !is_ignored_process(&w.exe_path))
            .map(|w| {
                let classified = apps::classify(&w.exe_path, &w.title);
                WindowInfo {
                    id: w.id,
                    pid: w.pid,
                    rect: w.rect,
                    title: w.title.clone(),
                    app: classified.name,
                    category: classified.category,
                    minimized: w.minimized,
                    fullscreen: !w.minimized && self.is_fullscreen(w),
                }
            })
            .collect())
    }
}
