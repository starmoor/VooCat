//! 感知状态机运行时推演：焦点时段确认、在场状态迁移、工作刻度累计、会话生命周期与窗口快照匹配。

use super::*;

impl Perception {
    /// 前台窗口换了，当前时段到此为止，新的一段从 `now` 起。
    pub fn focus_changed(
        &mut self,
        info: &AppInfo,
        title: &str,
        now: UnixMs,
        out: &mut Vec<Signal>,
    ) {
        // 锁屏、远程断开、离开期间前台怎么变都不是主人在用，不起段；
        // 回来之后靠下一拍的前台事件重新起段，否则不锁屏走开几小时会全记在最后那个窗口上。
        if self.user_gone() {
            return;
        }
        let same_window = self
            .focus
            .as_ref()
            .is_some_and(|f| f.app == info.name && f.title == title && f.category == info.category);
        if same_window {
            return;
        }
        let from = self.focus.as_ref().map(|f| f.category);
        let mut closed_now = self.focus.take();
        if let Some(current) = closed_now.as_mut() {
            // 终点不早于起点：往回拨过的注入事件可以比起点的时刻还早，那样的时段落盘是一条负长度。
            current.end = now.max(current.start);
            // 刚才那段太短：新窗口又回到之前那段同一件事，就把它并回去，否则留着等确认。
            let absorb = current.duration_ms() < MIN_SPAN_MS
                && self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.app == info.name && p.category == info.category);
            if absorb {
                if let Some(pending) = self.pending.as_mut() {
                    pending.end = now.max(pending.end);
                }
                closed_now = None;
            }
        }
        if let Some(current) = closed_now {
            self.confirm(current);
        }
        self.focus = Some(FocusSpan {
            app: info.name.to_string(),
            category: info.category,
            title: title.to_string(),
            start: now,
            end: now,
        });
        if from != Some(info.category) {
            out.push(Signal::FocusCategoryChanged {
                from,
                to: info.category,
            });
        }
    }

    /// 把一段放进待确认位，之前待确认的那段就算定稿。
    fn confirm(&mut self, span: FocusSpan) {
        if let Some(previous) = self.pending.take() {
            self.closed.push_back(previous);
        }
        self.pending = Some(span);
    }

    /// 当前时段已经撑过了最短时长，待确认的那段可以定稿了。
    fn settle(&mut self, now: UnixMs) {
        let long_enough = self
            .focus
            .as_ref()
            .is_some_and(|f| now.0.saturating_sub(f.start.0) >= MIN_SPAN_MS);
        if long_enough && let Some(pending) = self.pending.take() {
            self.closed.push_back(pending);
        }
    }

    /// 用户走开了：进行中的焦点段落定，待确认的那段一并交出去。
    /// 工作累计不在这里清，由 tick 里的休息判定按时间差处理。
    pub fn interrupt(&mut self, now: UnixMs) {
        if let Some(mut current) = self.focus.take() {
            current.end = now.max(current.start);
            self.confirm(current);
        }
        if let Some(pending) = self.pending.take() {
            self.closed.push_back(pending);
        }
    }

    pub fn tick(&mut self, now_mono: MonoMs, now: UnixMs, idle_ms: u64, out: &mut Vec<Signal>) {
        // 时长按真实流逝算，拍与拍的间隔并不固定。
        let dt = self
            .last_tick_at
            .map(|t| now_mono.0.saturating_sub(t.0))
            .unwrap_or(0)
            .min(MAX_DT_MS);
        // 单调时刻倒退时这一拍记零，基准也不往前挪，否则补回来的那一拍会把同一段时间再算一遍。
        if self.last_tick_at.is_none_or(|t| now_mono >= t) {
            self.last_tick_at = Some(now_mono);
        }
        self.idle_ms = idle_ms;
        self.activity *= 0.5_f64.powf(dt as f64 / ACTIVITY_HALF_LIFE_MS);
        self.cursor_speed *= 0.5_f32.powf(dt as f32 / 500.0);
        self.settle(now);

        // 锁屏与远程断开只听会话事件的，空闲时长再怎么变都不改在场状态。
        let away_like = matches!(self.presence, Presence::Locked | Presence::Disconnected);
        if !away_like {
            let wanted = if idle_ms >= AWAY_AFTER_MS {
                Presence::Away
            } else if idle_ms >= IDLE_AFTER_MS {
                Presence::Idle
            } else {
                Presence::Active
            };
            self.set_presence(wanted, now, out);
        }

        // 主人在场、焦点又在工作类目上才算连续工作。发呆与离开都不计，
        // 清零的判定不看焦点在不在：走开超过五分钟同样是休息。
        let working = self.presence == Presence::Active
            && self.focus.as_ref().is_some_and(|f| f.category.is_work());
        if working {
            self.work_ms = self.work_ms.saturating_add(dt);
            self.last_work_at = Some(now);
            let minutes = (self.work_ms / 60_000).min(u64::from(u32::MAX)) as u32;
            let next_count = self.work_streak_announced.saturating_add(1);
            let next_mark = next_count.saturating_mul(WORK_STREAK_STEP_MIN);
            if next_count > self.work_streak_announced && minutes >= next_mark {
                self.work_streak_announced = next_count;
                out.push(Signal::WorkStreak(next_mark));
            }
        } else if let Some(last) = self.last_work_at
            && now.0.saturating_sub(last.0) >= WORK_BREAK_MS
        {
            self.work_ms = 0;
            self.work_streak_announced = 0;
            self.last_work_at = None;
        }
    }

    fn set_presence(&mut self, wanted: Presence, now: UnixMs, out: &mut Vec<Signal>) {
        if wanted == self.presence {
            return;
        }
        let from = self.presence;
        self.presence = wanted;
        self.presence_since = now;
        out.push(Signal::PresenceChanged { from, to: wanted });
        match wanted {
            Presence::Idle | Presence::Away => {
                // 此刻的空闲时长就是距最后一次输入的时间，倒推出来的才是走的时刻。
                self.left_at = Some(UnixMs(now.0.saturating_sub(self.idle_ms)));
                // 判定人已离开，焦点段落定。判定之前那段空闲仍算在使用里，
                // 读长文、看视频不碰键鼠不至于整段不算。
                if wanted == Presence::Away {
                    self.interrupt(now);
                }
            }
            // 回来时空闲时长已经缩成“距回来那一下输入”，拿它倒推只会得到刚刚，所以走的时间要提前记下。
            Presence::Active => {
                if let Some(left) = self.left_at.take() {
                    out.push(Signal::Returned(Box::new(Away { left, back: now })));
                }
            }
            Presence::Locked | Presence::Disconnected => {}
        }
    }

    /// 人不在：锁屏、远程断开，或空闲久到判定离开。
    fn user_gone(&self) -> bool {
        matches!(
            self.presence,
            Presence::Locked | Presence::Disconnected | Presence::Away
        )
    }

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
