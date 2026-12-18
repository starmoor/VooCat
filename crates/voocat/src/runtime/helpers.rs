//! 运行时辅助函数与 `App` 单轮步进、中枢锁与持久化收口方法（渲染组装、定位与气泡点击见 `helpers/render.rs`）。

use super::*;

mod render;
#[cfg(test)]
pub(super) use render::render;
pub(super) use render::{default_pos, first_frame, monitor_of, render_rig, render_rig_scene};

pub(super) fn local_day(
    platform: &dyn Platform,
    unix: whisker_core::time::UnixMs,
) -> whisker_core::time::LocalDay {
    local_parts(unix, platform.local_offset_secs(unix)).0
}

/// 管道线程：把一行请求转给主循环，等回话。主循环卡死时通过原子 CAS 标为作废，彻底避免幽灵执行。
pub(super) fn answer(control_tx: &Sender<ControlRequest>, line: &str) -> String {
    let (reply_tx, reply_rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(REQ_PENDING));
    let forwarded = control_tx.send(ControlRequest {
        line: line.trim().to_string(),
        reply: reply_tx,
        state: Arc::clone(&state),
    });
    if forwarded.is_err() {
        return control::error("实例正在退出").to_string();
    }
    match reply_rx.recv_timeout(CONTROL_TIMEOUT) {
        Ok(reply) => reply,
        Err(_) => {
            if state
                .compare_exchange(
                    REQ_PENDING,
                    REQ_ABANDONED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err()
                && let Ok(reply) = reply_rx.recv_timeout(CONTROL_CLAIMED_GRACE)
            {
                return reply;
            }
            control::error(control::LOOP_NO_ANSWER).to_string()
        }
    }
}

impl App {
    /// 处理一轮：控制请求、窗口事件、光标轮询、节拍。
    pub(super) fn step(
        &mut self,
        control_rx: &Receiver<ControlRequest>,
        last_tick: &mut Option<MonoMs>,
    ) -> io::Result<()> {
        let now = self.clock.mono();
        self.report_pipe_death();
        self.answer_control(control_rx);
        self.poll_brain();
        self.poll_worker();
        let ui_events = self.collect_ui();
        self.feed(ui_events)?;
        self.poll_onboard_ui()?;
        self.poll_debug_window()?;
        if self.relayout_requested {
            self.relayout_requested = false;
            self.monitors_changed()?;
        }
        // 抓不到窗口外的松开事件时，靠左键状态发现已经松手，否则内核会一直停在拖动态。
        if self.drag_anchor.is_some() && !matches!(self.platform.left_button_down(), Ok(true)) {
            let was_active = self.drag_active;
            self.drag_anchor = None;
            self.drag_active = false;
            if was_active {
                self.feed(vec![Event::DragEnd])?;
            }
        }
        // 控制请求或窗口消息已经要退出了，不再多轮询、多画一帧。
        if self.exit_code.is_some() {
            return Ok(());
        }
        // 光标放在窗口事件之后查：拖动刚挪过窗口，命中测试要拿挪完的位置算。
        // 查不到就沿用上一次的位置，比如没有交互桌面时。只报一次，别刷屏。
        let mut events = Vec::new();
        if self.pending_drag_release.is_some_and(|until| now >= until) {
            self.pending_drag_release = None;
            events.push(Event::DragEnd);
        }
        match self.polled_cursor() {
            Ok(Some(cursor)) => {
                self.cursor_warned = false;
                events.push(Event::Cursor {
                    pos: cursor,
                    on_body: self.on_body(cursor),
                });
            }
            Ok(None) => {}
            Err(e) => {
                if !self.cursor_warned {
                    self.cursor_warned = true;
                    self.logger
                        .warn("run", &format!("查不到光标位置，猫不再跟随鼠标：{e}"));
                }
            }
        }
        // 节拍按帧间隔来。光标轮询与窗口消息都会把主循环提前叫醒，那时只更新状态，不多画一帧。
        let ticked = self.world.tick_due(*last_tick, now);
        if ticked {
            self.observe(&mut events, now);
            events.push(Event::Tick { now });
            *last_tick = Some(now);
        }
        self.feed(events)?;
        self.maybe_restore_pending_reminder();
        if let Some(msg) = self.world.take_pass_reject() {
            self.logger.info("debug", msg);
            self.set_debug_feedback_tagged("walk", msg);
            self.maybe_update_debug_window(now, true);
        }
        if let Some(msg) = self.world.take_walk_stop_reason() {
            self.logger.info("debug", msg);
            self.set_debug_feedback_tagged("walk", msg);
            self.maybe_update_debug_window(now, true);
        }
        self.sync_onboard_ui();
        // 心思在内核里已经读过信号。取出来转给订阅了 signal 的 mod；取走的只有心思看过的那一段，
        // 不取会越攒越多。开箱期间不派发给 mod。
        let block_mods = self.world.is_onboarding()
            || self.world.is_departing()
            || self.world.perception().password_focus
            || self.world.cover_phase() != whisker_core::gaze::CoverPhase::Off;
        for signal in self.world.take_signals() {
            if !block_mods {
                self.mod_signal(&signal);
            }
        }
        if ticked {
            if !block_mods {
                self.mod_timers(now);
                self.flush_mod_speech();
            }
            self.maybe_update_debug_window(now, false);
        }
        Ok(())
    }

    /// 把一批事件依次喂给内核，逐个执行效果。
    pub(super) fn feed(&mut self, events: Vec<Event>) -> io::Result<()> {
        for event in events {
            let is_ack = matches!(event, Event::BubbleAck);
            let acked_id = is_ack
                .then(|| {
                    self.world
                        .bubble_reminder_id(self.clock.mono())
                        .map(str::to_string)
                })
                .flatten();
            if matches!(event, Event::PasswordFocus { focused: true, .. }) {
                self.park_active_reminder();
            }
            for effect in self.world.handle(event) {
                self.execute(effect)?;
            }
            if is_ack {
                self.on_bubble_ack(acked_id.as_deref());
            }
        }
        Ok(())
    }

    /// 抢传感器中枢命名锁：抢到后打开使用记录并攥住锁直到退出；中枢退出时由别的实例自动接任。
    /// 记录目录打不开时立刻放锁，让别的实例有机会接手。
    pub(super) fn try_become_hub(&mut self, takeover: bool) -> bool {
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

    /// 控制通道的线程只会因为出错才退出。它退了以后实例看着一切正常，status、stop 却连不上，
    /// 所以每轮看一眼，死了就把原因记进实例日志，只记一次。
    pub(super) fn report_pipe_death(&mut self) {
        if let Some(death) = &self.pipe_death
            && let Some(reason) = death.get()
        {
            self.logger.error(
                "run",
                &format!("控制通道停了，status、stop 从此连不上这个实例：{reason}"),
            );
            self.pipe_death = None;
        }
    }

    /// 这一拍该用的光标位置：测试注入优先，其次是真实光标。真实光标查不到时把错误带出去。
    pub(super) fn polled_cursor(&self) -> io::Result<Option<Point>> {
        let now = self.clock.mono();
        if let Some((pos, until)) = self.cursor_override
            && now <= until
        {
            return Ok(Some(pos));
        }
        self.platform.cursor_pos().map(Some)
    }

    /// 此刻的本地时间，给大模型拼提示词用。与节拍用同一个时区，测试注入的时段两边一致。
    pub(super) fn local_now(&self) -> LocalTime {
        let now = self.clock.unix();
        local_parts(now, self.local_offset(self.clock.mono())).1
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
