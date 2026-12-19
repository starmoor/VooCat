//! 感知状态机生命周期硬边界（锁屏、断开、休眠/唤醒）、窗口快照匹配与静默判定。

use super::*;

impl Perception {
    /// 锁屏、断开、睡眠这类硬边界。
    pub fn lifecycle(&mut self, event: Lifecycle, now: UnixMs, out: &mut Vec<Signal>) {
        match event {
            Lifecycle::Boot => out.push(Signal::Booted),
            Lifecycle::Lock => self.hard_away(Presence::Locked, now, out),
            Lifecycle::RemoteDisconnect => self.hard_away(Presence::Disconnected, now, out),
            Lifecycle::Suspend => {
                self.suspended_at = Some(now);
                self.hard_away(Presence::Away, now, out);
            }
            Lifecycle::Resume => {
                // 醒来之后人在不在，交给下一拍按空闲时长判断；这里只报睡了多久。
                if let Some(at) = self.suspended_at.take() {
                    out.push(Signal::Resumed {
                        slept_ms: now.0.saturating_sub(at.0),
                    });
                }
            }
            Lifecycle::Unlock | Lifecycle::RemoteConnect => {
                let from = self.presence;
                // 会话事件直接把人请回来，之前记的“什么时候走的”不再对得上这一次。
                self.left_at = None;
                if from != Presence::Active {
                    // 走的时刻是进入锁屏或断开的那一刻，当时记在 presence_since 里。
                    let left = self.presence_since;
                    self.presence = Presence::Active;
                    self.presence_since = now;
                    out.push(Signal::PresenceChanged {
                        from,
                        to: Presence::Active,
                    });
                    out.push(Signal::Returned(Box::new(Away { left, back: now })));
                }
            }
        }
        out.push(Signal::Session(event));
    }

    fn hard_away(&mut self, to: Presence, now: UnixMs, out: &mut Vec<Signal>) {
        self.interrupt(now);
        let from = self.presence;
        // 人已经不在了，走的时刻沿用最早那一次。锁着屏电脑又睡下去、醒来时系统先锁屏再解锁，
        // 这些后来的边界中间人没有回来过，改写走的时间会把两个小时的晚饭算成十几秒。
        // 取更早的而不是原样保留：往回拨过的注入事件可以比上一次判定还早。
        self.presence_since = if self.user_gone() {
            self.presence_since.min(now)
        } else {
            now
        };
        self.presence = to;
        out.push(Signal::PresenceChanged { from, to });
    }

    fn find_focus_rect(&self) -> Option<Rect> {
        let focus = self.focus.as_ref()?;
        self.windows
            .iter()
            .find(|w| !w.minimized && w.app == focus.app && w.title == focus.title)
            .or_else(|| {
                self.windows
                    .iter()
                    .find(|w| !w.minimized && w.app == focus.app)
            })
            .map(|w| w.rect)
    }

    pub fn snapshot_windows(&mut self, windows: Vec<WindowInfo>) {
        self.windows = windows;
        if let Some(rect) = self.find_focus_rect() {
            self.focus_rect = Some(rect);
        }
    }

    /// 更新前台窗口的屏幕矩形。没带矩形时试着从可见窗口快照里找对应的。
    pub fn set_focus_rect(&mut self, rect: Option<Rect>) {
        self.focus_rect = rect.or_else(|| self.find_focus_rect());
    }

    /// 有没有窗口把某一块显示器整个盖住，不限主屏。
    pub fn has_fullscreen(&self) -> bool {
        self.windows.iter().any(|w| w.fullscreen && !w.minimized)
    }

    /// 是否存在可见、非最小化且处于会议进行中的非系统窗口。
    pub fn in_meeting(&self) -> bool {
        self.windows.iter().any(|w| {
            !w.minimized
                && w.category != Category::System
                && crate::apps::is_meeting_window(&w.app, &w.title)
        })
    }

    /// 当前是否应进入静默策略（全屏应用覆盖或会议进行中）。
    pub fn is_quiet(&self) -> bool {
        self.has_fullscreen() || self.in_meeting()
    }
}
