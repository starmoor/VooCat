//! 感知接线：把平台的查询结果翻成内核事件。前台窗口、空闲时长、可见窗口快照都在这里。
//! 钩子回调里只记一个“前台变了”的标记，真正去查放在主循环里做，免得拖慢系统输入。

use whisker_core::{
    apps::{self, Category},
    event::Event,
    geom::Rect,
    perceive::WindowInfo,
    time::MonoMs,
};
use whisker_platform::info::{Monitor, RawWindow};

use super::App;

/// 窗口快照的最短间隔，毫秒。枚举一次要一两毫秒，不必每拍都做。
const SNAPSHOT_EVERY_MS: u64 = 3000;

/// 这些进程的窗口一闪而过，不算换了事：输入法候选窗、输入法宿主。
const IGNORED_PROCESSES: &[&str] = &["ctfmon.exe", "textinputhost.exe"];

/// 当前前台窗口，已分类。没有前台、或是该忽略的窗口时返回 None。
pub(super) fn foreground_now(app: &App) -> Option<(String, String, Category, u32)> {
    let info = app.platform.foreground().ok()??;
    let file = info
        .exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if IGNORED_PROCESSES.contains(&file.as_str()) {
        return None;
    }
    let classified = apps::classify(&info.exe_path, &info.title);
    Some((classified.name, info.title, classified.category, info.pid))
}

impl App {
    /// 每拍一次：报现状，必要时查前台窗口并拍一张桌面快照。
    pub(super) fn observe(&mut self, events: &mut Vec<Event>, mono: MonoMs) {
        // 测试注入优先，其次是系统报告的空闲时长。
        let idle_ms = self
            .idle_override
            .filter(|(_, until)| mono <= *until)
            .map(|(ms, _)| ms)
            .unwrap_or_else(|| self.platform.last_input_ms().unwrap_or(0));
        events.push(Event::Observe {
            now: self.clock.unix(),
            mono,
            idle_ms,
        });
        let snapshot_due = mono.0.saturating_sub(self.last_snapshot.0) >= SNAPSHOT_EVERY_MS;
        if !self.focus_dirty && !snapshot_due {
            return;
        }
        self.focus_dirty = false;
        self.last_snapshot = mono;
        if let Some((exe, title, category, pid)) = foreground_now(self) {
            events.push(Event::Focus {
                exe,
                title,
                category,
                pid,
                now: self.clock.unix(),
            });
        }
        events.push(Event::Windows(self.snapshot()));
    }

    /// 可见窗口快照，顺带分好类、标出全屏的。
    fn snapshot(&self) -> Vec<WindowInfo> {
        let Ok(raw) = self.platform.visible_windows() else {
            return Vec::new();
        };
        raw.iter()
            .map(|w| {
                let classified = apps::classify(&w.exe_path, &w.title);
                WindowInfo {
                    id: w.id,
                    rect: w.rect,
                    title: w.title.clone(),
                    app: classified.name,
                    category: classified.category,
                    minimized: w.minimized,
                    fullscreen: self.is_fullscreen(w),
                }
            })
            .collect()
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
    }
}
