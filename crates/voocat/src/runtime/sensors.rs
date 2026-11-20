//! 感知接线：把平台的查询结果翻成内核事件。前台窗口、空闲时长、可见窗口快照都在这里。
//! 钩子回调里只记一个“前台变了”的标记，真正去查放在主循环里做，免得拖慢系统输入。

use std::io;

use whisker_core::{
    apps::{self, Category},
    event::Event,
    geom::Rect,
    perceive::WindowInfo,
    terrain::{FAST_POLL_MS, TrackedWindow},
    time::MonoMs,
};
use whisker_platform::info::{Monitor, RawWindow};

use super::App;

/// 窗口快照的最短间隔，毫秒。枚举一次要一两毫秒，不必每拍都做。
const SNAPSHOT_EVERY_MS: u64 = 3000;
/// 密码框焦点轮询间隔，毫秒。兼顾反应及时与低开销。
const PASSWORD_POLL_MS: u64 = 250;

/// 这些进程的窗口一闪而过，不算换了事：输入法候选窗、输入法宿主。
const IGNORED_PROCESSES: &[&str] = &["ctfmon.exe", "textinputhost.exe"];

/// 判断可执行文件路径是否属于应忽略的瞬态输入法/系统宿主进程。
pub(super) fn is_ignored_process(exe_path: &str) -> bool {
    let file = exe_path
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default();
    IGNORED_PROCESSES
        .iter()
        .any(|p| p.eq_ignore_ascii_case(file))
}

/// 当前前台窗口，已分类。没有前台、或是该忽略的窗口时返回 None。
pub(super) fn foreground_now(app: &App) -> Option<(String, String, Category, u32, Option<Rect>)> {
    let info = app.platform.foreground().ok()??;
    if is_ignored_process(&info.exe_path) {
        return None;
    }
    let classified = apps::classify(&info.exe_path, &info.title);
    Some((
        classified.name,
        info.title,
        classified.category,
        info.pid,
        info.rect,
    ))
}

impl App {
    /// 每拍一次：报现状，必要时接任传感器中枢、查前台窗口、密码框焦点并拍一张桌面快照。
    pub(super) fn observe(&mut self, events: &mut Vec<Event>, mono: MonoMs) {
        if self.usage_lock.is_none()
            && mono.0.saturating_sub(self.last_hub_check.0) >= self.hub_retry_ms
        {
            self.last_hub_check = mono;
            self.try_become_hub(true);
        }
        if self
            .last_peer_sync
            .is_none_or(|last| mono.0.saturating_sub(last.0) >= super::peers::PEER_SYNC_MS)
        {
            self.last_peer_sync = Some(mono);
            let (peers, actions) = self.sync_peers(mono);
            events.push(Event::Peers(peers));
            for (id, action) in actions {
                events.push(Event::PeerAction {
                    id,
                    action,
                    now: mono,
                });
            }
        }
        // 先同步单调时钟（仅向前推进，不影响 dt），避免前移的 `Windows` 拿到过期的 `last_mono` 绕过稳定门控。
        self.world.note_mono(mono);
        // `terrain_recheck` 仅触发慢通道窗口快照，不污染 `focus_dirty`（避免无谓查询前台与 UIA 密码框）。
        let terrain_recheck = self.world.take_terrain_recheck();
        let was_focus_dirty = self.focus_dirty;
        let snapshot_due = mono.0.saturating_sub(self.last_snapshot.0) >= SNAPSHOT_EVERY_MS;
        // 密码框焦点排在 `WindowTracked`/`Focus`/`Windows`/`Observe` 之前，避免同拍切入密码框时先发出 `Speak`/`Flavor`。
        let password_due = was_focus_dirty
            || mono.0.saturating_sub(self.last_password_check.0) >= PASSWORD_POLL_MS;
        if password_due {
            self.last_password_check = mono;
            let focused = match self.password_override {
                Some(v) => v,
                None => self.platform.focused_is_password().unwrap_or(false),
            };
            if focused != self.last_password_focus {
                self.last_password_focus = focused;
                events.push(Event::PasswordFocus { focused, now: mono });
            }
        }
        // 快通道（100ms）与慢通道（前台/3s 窗口快照）排在 `Observe` 之前，确保同拍全屏与支撑判定看到最新窗口。
        self.poll_tracked_window(events, mono);
        if was_focus_dirty || snapshot_due {
            self.focus_dirty = false;
            // 测试注入优先，其次才是真实前台。注入有效期内不被真实前台冲掉。
            let injected = self
                .focus_override
                .as_ref()
                .filter(|(_, _, until)| mono <= *until)
                .map(|(exe, title, _)| (exe.clone(), title.clone(), 0));
            let focus = match injected {
                Some((exe, title, pid)) => {
                    let info = apps::classify(&exe, &title);
                    Some((info.name, title, info.category, pid, None))
                }
                None => foreground_now(self),
            };
            if let Some((exe, title, category, pid, rect)) = focus {
                events.push(Event::Focus {
                    exe,
                    title,
                    category,
                    pid,
                    rect,
                    now: self.clock.unix(),
                });
            }
        }
        if was_focus_dirty || snapshot_due || terrain_recheck {
            self.last_snapshot = mono;
            match self.snapshot() {
                Ok(windows) => {
                    self.snapshot_warned = false;
                    if self.windows_override.is_none() {
                        self.pending_real_snapshot = false;
                    }
                    events.push(Event::Windows(windows));
                }
                Err(e) => {
                    // 枚举失败就留着上一张快照。交一张空表会把上一张好的冲掉，全屏判断跟着失灵。只报一次。
                    if !self.snapshot_warned {
                        self.snapshot_warned = true;
                        self.logger
                            .warn("run", &format!("枚举可见窗口失败，沿用上一张快照：{e}"));
                    }
                }
            }
        }
        // 测试注入优先，其次是系统报告的空闲时长。
        let idle_ms = self
            .idle_override
            .filter(|(_, until)| mono <= *until)
            .map(|(ms, _)| ms)
            .unwrap_or_else(|| match self.platform.last_input_ms() {
                Ok(ms) => ms,
                Err(e) => {
                    // 查不到就沿用上一拍的值。当成零等于说“刚有过输入”，人不在也会算成在场。只报一次。
                    if !self.idle_warned {
                        self.idle_warned = true;
                        self.logger
                            .warn("run", &format!("查不到空闲时长，沿用上一拍的值：{e}"));
                    }
                    self.world.perception().idle_ms
                }
            });
        let now = self.clock.unix();
        let offset_secs = self.local_offset(mono);
        let (_, local) = whisker_core::time::local_parts(now, offset_secs);
        let hour = (local.0 / 3600) as u8;
        if self.world.local_hour() != Some(hour) {
            events.push(Event::LocalHour { hour });
        }
        events.push(Event::Observe {
            now,
            mono,
            idle_ms,
            offset_secs,
        });
    }

    /// 写入本实例在场心跳（含可传染动作）并读取合并后的同伴列表及动作事件。
    pub(super) fn sync_peers(
        &mut self,
        mono: MonoMs,
    ) -> (
        Vec<whisker_core::event::PeerCat>,
        Vec<(String, whisker_core::event::PeerAction)>,
    ) {
        let dir = self.dirs.shared_dir().join("peers");
        let pose = self.world.pose(mono);
        let action = self.world.own_peer_action();
        match super::peers::write_presence(
            &dir,
            &self.id,
            self.world.pos,
            self.world.head_center(),
            pose.flip,
            action,
            self.clock.unix(),
        ) {
            Ok(()) => self.peer_warned = false,
            Err(e) => {
                if !self.peer_warned {
                    self.peer_warned = true;
                    self.logger
                        .warn("run", &format!("写入同伴在场心跳失败：{e}"));
                }
            }
        }
        let (mut peers, actions) =
            super::peers::read_peers_with_actions(&dir, &self.id, self.clock.unix());
        self.merge_peer_pings(&mut peers, mono);
        (peers, actions)
    }

    /// 合并共享目录里的在场同伴与尚未过期的管道通知，按 id 去重排序。
    pub(super) fn merged_peers(&mut self, mono: MonoMs) -> Vec<whisker_core::event::PeerCat> {
        let dir = self.dirs.shared_dir().join("peers");
        let mut peers = super::peers::read_peers(&dir, &self.id, self.clock.unix());
        self.merge_peer_pings(&mut peers, mono);
        peers
    }

    fn merge_peer_pings(&mut self, peers: &mut Vec<whisker_core::event::PeerCat>, mono: MonoMs) {
        self.peer_pings.retain(|(_, until)| mono <= *until);
        for (ping, _) in &self.peer_pings {
            if let Some(existing) = peers.iter_mut().find(|p| p.id == ping.id) {
                *existing = ping.clone();
            } else {
                peers.push(ping.clone());
            }
        }
        peers.sort_by(|a, b| a.id.cmp(&b.id));
    }

    /// 本地时区偏移。测试注入优先：把本地时间挪到别的时间段。
    pub(super) fn local_offset(&self, mono: MonoMs) -> i32 {
        self.clock_override
            .filter(|(_, until)| mono <= *until)
            .map(|(offset, _)| offset)
            .unwrap_or_else(|| self.platform.local_offset_secs(self.clock.unix()))
    }

    /// 重置全部 100ms 快通道轮询时间戳（切换/重置目标窗或注入列表时调用）。
    pub(super) fn reset_fast_poll(&mut self) {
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
    fn poll_tracked_window(&mut self, events: &mut Vec<Event>, mono: MonoMs) {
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
    pub(super) fn snapshot(&self) -> io::Result<Vec<WindowInfo>> {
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

    /// 把某块显示器整个盖住就是全屏，游戏与视频常见。
    fn is_fullscreen(&self, window: &RawWindow) -> bool {
        self.monitors
            .iter()
            .any(|m: &Monitor| covers(window.rect, m.bounds))
    }
}

/// `inner` 是否把 `outer` 整个盖住。
fn covers(inner: Rect, outer: Rect) -> bool {
    inner.x <= outer.x
        && inner.y <= outer.y
        && inner.right() >= outer.right()
        && inner.bottom() >= outer.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covering_needs_both_edges_beyond() {
        let screen = Rect::new(0, 0, 1920, 1080);
        assert!(covers(Rect::new(-10, -10, 1940, 1100), screen));
        assert!(!covers(Rect::new(0, 0, 1920, 1040), screen));
        // 副屏摆在主屏左边时坐标是负的，右缘照样要超出显示器的右缘才算盖住。
        let left = Rect::new(-1920, 0, 1920, 1080);
        assert!(covers(Rect::new(-1920, 0, 1920, 1080), left));
        assert!(!covers(Rect::new(-1920, 0, 1900, 1080), left));
    }

    #[test]
    fn ignored_processes_match_basename_case_insensitively() {
        assert!(is_ignored_process(r"C:\Windows\System32\CTFMON.EXE"));
        assert!(is_ignored_process("/sys/TextInputHost.exe"));
        assert!(is_ignored_process("ctfmon.exe"));
        assert!(is_ignored_process(r"C:/Windows\ctfmon.exe\"));
        assert!(!is_ignored_process(r"C:\Program Files\Code\Code.exe"));
        assert!(!is_ignored_process(""));
    }
}
