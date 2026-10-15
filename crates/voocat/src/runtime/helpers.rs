//! 运行时辅助函数与 `App` 单轮步进、渲染和持久化收口方法。

use super::*;

/// 画一整窗：猫加上它此刻的话。没有字体就只画猫，窗口大小不变。
/// 每一帧都是整窗，所以说话与收话时窗口不改尺寸，猫也不会上下跳；`relayout` 报给内核的
/// 头部位置里带着气泡区的 96，只有整窗才对得上。
#[cfg(test)]
pub(super) fn render(app: &App, pose: &Pose) -> io::Result<Frame> {
    render_rig(app, &whisker_core::rig::RigPose::from_pose(pose))
}

/// 按连续骨骼姿态画一整窗：猫加上它此刻的话。
pub(super) fn render_rig(app: &App, rig: &whisker_core::rig::RigPose) -> io::Result<Frame> {
    let speech = app.font.as_ref().and(app.world.speech(app.clock.mono()));
    let onboard = app.world.onboard_visual();
    let occluders: Vec<_> = app
        .world
        .window_occluders()
        .into_iter()
        .map(|occ| whisker_core::behavior::WindowOccluder {
            rect: Rect::new(
                occ.rect.x.saturating_sub(app.world.pos.x),
                occ.rect.y.saturating_sub(app.world.pos.y),
                occ.rect.w,
                occ.rect.h,
            ),
            style: occ.style,
        })
        .collect();
    scene::render_rig_with_onboard_and_occluder_pass(
        rig,
        &app.look,
        speech,
        onboard.as_ref(),
        app.font.as_ref(),
        app.scale,
        scene::OccluderPass {
            occluders: &occluders,
            shadow_tone: app.shadow.tone(),
        },
    )
    .map(|scene| scene.frame)
}

/// 窗后阴影背景亮度采样节流间隔（毫秒），避免逐帧截屏。
const SHADOW_SAMPLE_INTERVAL_MS: u64 = 160;
/// 遮挡重叠中心位移达到该阈值（像素）时提前重采，跨明暗窗口边界更及时。
const SHADOW_SHIFT_PX: i32 = 28;
/// 背景亮度指数滑动平均系数。
const SHADOW_EMA_ALPHA: f32 = 0.45;

/// 自适应穿窗阴影采样器：按时间与位移节流采样下层亮度，并带 EMA 与滞回输出剪影配色。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ShadowTracker {
    active: bool,
    tone: scene::ShadowTone,
    smoothed_luma: Option<f32>,
    last_sample: Option<MonoMs>,
    last_center: Option<Point>,
}

impl ShadowTracker {
    pub(super) fn tone(&self) -> scene::ShadowTone {
        self.tone
    }

    /// 供调试面板遥测展示的当前阴影状态；未处于阴影遮挡时返回 `None`。
    pub(super) fn status_label(&self) -> Option<String> {
        if !self.active {
            return None;
        }
        let kind = if self.tone.is_light {
            "亮影"
        } else {
            "暗影"
        };
        match self.smoothed_luma {
            Some(luma) => Some(format!(
                "{kind} (亮度={luma:.2}, α={:.0}%)",
                self.tone.alpha * 100.0
            )),
            None => Some(format!("默认{kind} (未采样)")),
        }
    }

    pub(super) fn update(
        &mut self,
        region: Option<Rect>,
        now: MonoMs,
        sample: impl FnOnce(Rect) -> Option<f32>,
    ) -> Option<String> {
        let Some(r) = region.filter(|r| r.w > 0 && r.h > 0) else {
            *self = Self::default();
            return None;
        };
        self.active = true;
        let center = Point::new(r.x.saturating_add(r.w / 2), r.y.saturating_add(r.h / 2));
        let due = self
            .last_sample
            .is_none_or(|t| now.0.saturating_sub(t.0) >= SHADOW_SAMPLE_INTERVAL_MS);
        let shifted = self
            .last_center
            .is_some_and(|c| (center.x - c.x).abs().max((center.y - c.y).abs()) >= SHADOW_SHIFT_PX);
        if !due && !shifted {
            return None;
        }
        self.last_sample = Some(now);
        self.last_center = Some(center);
        let raw = sample(r)?;
        if !raw.is_finite() {
            return None;
        }
        let first = self.smoothed_luma.is_none();
        let prev_light = self.tone.is_light;
        let luma = match self.smoothed_luma {
            Some(prev) => prev + (raw - prev) * SHADOW_EMA_ALPHA,
            None => raw,
        };
        self.smoothed_luma = Some(luma);
        self.tone = scene::ShadowTone::for_background_luma(luma, prev_light);
        if first || self.tone.is_light != prev_light {
            let verb = if first { "启用" } else { "切换" };
            let kind = if self.tone.is_light {
                "亮影"
            } else {
                "暗影"
            };
            return Some(format!(
                "{verb}{kind}（背景亮度={luma:.2}，α={:.0}%）",
                self.tone.alpha * 100.0
            ));
        }
        None
    }
}

/// 开窗前的第一帧：默认姿态的猫站在整窗里，没有话，所以用不着字体。
/// 窗口按它的尺寸开，首帧上屏才不用改窗口大小。
pub(super) fn first_frame(look: &Look, scale: f32) -> io::Result<Frame> {
    scene::render(&Pose::default(), look, None, None, scale)
        .map(|scene| scene.frame)
        .map_err(|e| io::Error::other(format!("渲染失败：{e}")))
}

/// 开窗的位置是主屏上的窝：右下角往里留一点边。与换屏时搬窝用的是内核里同一个算法。
pub(super) fn default_pos(size: Point, primary: &Monitor) -> Point {
    whisker_core::behavior::home_nest(&primary.work, &Rect::new(0, 0, size.x, size.y))
}

/// 窗口落在这块屏幕上就用哪块显示器的下标。写死 0 会在副屏排前面时把窗口夹到别的屏。
pub(super) fn monitor_of(monitors: &[Monitor], pos: Point, size: Point) -> usize {
    let center = Rect::new(pos.x, pos.y, size.x, size.y).center();
    Monitor::index_containing(monitors, center).unwrap_or(0)
}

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
            self.drag_anchor = None;
            self.feed(vec![Event::DragEnd])?;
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
        let onboarding = self.world.is_onboarding();
        for signal in self.world.take_signals() {
            if !onboarding {
                self.mod_signal(&signal);
            }
        }
        if ticked {
            if !onboarding {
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
            for effect in self.world.handle(event) {
                self.execute(effect)?;
            }
        }
        Ok(())
    }

    /// 抢传感器中枢命名锁：抢到后打开使用记录并攥住锁直到退出；中枢退出时由别的实例自动接任。
    /// 记录目录打不开时立刻放锁，让别的实例有机会接手。
    pub(super) fn try_become_hub(&mut self, takeover: bool) -> bool {
        if self.usage_lock.is_some() {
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
                        true
                    }
                    Err(e) => {
                        self.logger.warn("run", &format!("使用记录目录打不开：{e}"));
                        drop(lock);
                        self.hub_retry_ms =
                            self.hub_retry_ms.saturating_mul(2).min(HUB_ELECT_MAX_MS);
                        false
                    }
                }
            }
            Ok(None) => {
                if !takeover {
                    self.logger
                        .info("run", "使用记录由别的实例负责写，本实例只算不写");
                }
                self.hub_retry_ms = HUB_ELECT_MS;
                false
            }
            Err(e) => {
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

    /// 光标是否压在猫身上可点像素上（窗后遮挡矩形内一律视为穿透，避免淡影挡住点击）。
    pub(super) fn on_body(&self, cursor: Point) -> bool {
        if self
            .world
            .window_occluders()
            .iter()
            .any(|occ| occ.rect.contains(cursor))
        {
            return false;
        }
        self.frame.is_opaque_at(
            cursor.x.saturating_sub(self.world.pos.x),
            cursor.y.saturating_sub(self.world.pos.y),
        )
    }

    /// 若当前存在窗后阴影遮挡，按节流策略采样下层背景亮度并更新剪影配色；状态首次建立或翻转时返回日志文案。
    pub(super) fn refresh_shadow_tone(&mut self, now: MonoMs) -> Option<String> {
        let region = self.shadow_overlap_region();
        let platform = self.platform.as_ref();
        self.shadow
            .update(region, now, |r| platform.sample_background_luma(r))
    }

    fn shadow_overlap_region(&self) -> Option<Rect> {
        let scale = if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        };
        let top_off = (whisker_core::pose::CAT_TOP * scale).round() as i32;
        let win_w = (whisker_core::pose::SCENE_SIZE.0 * scale).round() as i32;
        let win_h = (whisker_core::pose::SCENE_SIZE.1 * scale).round() as i32;
        let bx0 = self.world.pos.x;
        let by0 = self.world.pos.y.saturating_add(top_off);
        let bx1 = self.world.pos.x.saturating_add(win_w);
        let by1 = self.world.pos.y.saturating_add(win_h);
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        for occ in self.world.window_occluders() {
            if occ.style != whisker_core::behavior::OccluderStyle::Shadow {
                continue;
            }
            let ix0 = bx0.max(occ.rect.x);
            let iy0 = by0.max(occ.rect.y);
            let ix1 = bx1.min(occ.rect.x.saturating_add(occ.rect.w));
            let iy1 = by1.min(occ.rect.y.saturating_add(occ.rect.h));
            if ix0 < ix1 && iy0 < iy1 {
                bounds = Some(match bounds {
                    Some((x0, y0, x1, y1)) => (x0.min(ix0), y0.min(iy0), x1.max(ix1), y1.max(iy1)),
                    None => (ix0, iy0, ix1, iy1),
                });
            }
        }
        bounds.map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}
