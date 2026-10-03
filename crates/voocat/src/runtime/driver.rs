//! 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。

use std::{io, sync::mpsc::Receiver};

use whisker_core::{
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    perceive::Lifecycle,
    pose::{CAT_TOP, HEAD_CENTER},
    world::{MENU_ITEMS, fit_speech},
};
use whisker_platform::{
    info::{Monitor, SessionEvent},
    surface::UiEvent,
};

use super::{App, ControlRequest, brain, control, render_rig};

/// 动作类工具：改的是数值或行为。一轮回复里同一种只做一次，见 `use_brain_reply`。
pub(super) const BODY_TOOLS: &[&str] = &["stretch", "pounce", "drink", "eat"];
/// mod 改写的那句话至少挂这么久。规则版的反应话只有三秒，改长了的句子读不完。
const MOD_REWRITE_MIN_MS: u64 = 5000;
/// 猫自带的全部工具。名单要与 `run_tool` 的分支、`brain::tool_defs` 一致，有测试盯着。
/// mod 登记的工具不在这里，名字带 `<mod id>__` 前缀的交给 mod。
pub(super) const BUILTIN_TOOLS: &[&str] = &[
    "stretch",
    "pounce",
    "drink",
    "eat",
    "remember",
    "forget",
    "set_reminder",
];
/// 一轮回复里最多执行这么多个工具。条数由模型给，一条流的上限是 4 MiB，不封顶的话发疯的服务端
/// 能让主循环抢几万次提醒表的锁，猫在这期间一动不动。正常的回复只有零到三个。
pub(super) const MAX_TOOL_CALLS_PER_REPLY: usize = 16;
/// 控制请求进日志时最多抄这么多字。管道上的一行最长 64 KiB。
const REQUEST_BRIEF_CHARS: usize = 120;

/// 请求的开头一段，进日志用。
fn brief(line: &str) -> String {
    let mut out: String = line.chars().take(REQUEST_BRIEF_CHARS).collect();
    if line.chars().nth(REQUEST_BRIEF_CHARS).is_some() {
        out.push('…');
    }
    out
}

impl App {
    /// 把窗口事件翻成内核事件。拖动中窗口跟上之前会攒下好几条光标消息，只取最后一条。
    pub(super) fn collect_ui(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let Some(surface) = self.surface.as_mut() else {
            return events;
        };
        let mut delta: Option<(i32, i32)> = None;
        for ui in surface.drain() {
            match ui {
                UiEvent::LeftDown { x, y } => {
                    self.drag_anchor = Some((x, y));
                    delta = None;
                    events.push(Event::DragStart {
                        pos: Point::new(x, y),
                    });
                }
                UiEvent::Cursor { x, y } => delta = Some((x, y)),
                UiEvent::LeftUp { .. } => {
                    self.push_drag_delta(&mut events, delta);
                    self.drag_anchor = None;
                    events.push(Event::DragEnd);
                }
                UiEvent::RightUp { .. } => {
                    // 拖动中右键会弹出菜单，菜单的模态循环会抢走鼠标捕获，之后收不到左键松开，
                    // 内核就一直停在拖动态。拖动中不弹菜单。
                    if self.drag_anchor.is_none() {
                        events.push(Event::MenuRequest);
                    }
                }
                UiEvent::Close => events.push(Event::Quit {
                    reason: "窗口被关闭".into(),
                }),
                UiEvent::Mouse { kind, x, y } => events.push(Event::Mouse {
                    pos: Point::new(x, y),
                    kind,
                    now: self.clock.mono(),
                }),
                UiEvent::Key => events.push(Event::Key),
                // 钩子回调要立刻返回，查询留到下一拍。
                UiEvent::ForegroundChanged => self.focus_dirty = true,
                UiEvent::Lifecycle(what) => {
                    if what == SessionEvent::Suspend {
                        self.suspended_since = Some(self.clock.mono());
                    } else if matches!(what, SessionEvent::Resume)
                        && let Some(since) = self.suspended_since.take()
                    {
                        // 睡着的这段时间猫也在长饿长累。一拍的 dt 最多算五秒，不补的话睡一夜数值不动。
                        events.push(Event::CatchUp {
                            elapsed_ms: self.clock.mono().0.saturating_sub(since.0),
                        });
                    }
                    // 远程连入、解锁或休眠唤醒后，显示器拓扑、分辨率或 DPI 缩放可能已变化，重新枚举并布局。
                    if matches!(
                        what,
                        SessionEvent::RemoteConnect | SessionEvent::Unlock | SessionEvent::Resume
                    ) {
                        self.relayout_requested = true;
                    }
                    events.push(Event::Lifecycle {
                        what: match what {
                            SessionEvent::Lock => Lifecycle::Lock,
                            SessionEvent::Unlock => Lifecycle::Unlock,
                            SessionEvent::RemoteConnect => Lifecycle::RemoteConnect,
                            SessionEvent::RemoteDisconnect => Lifecycle::RemoteDisconnect,
                            SessionEvent::Suspend => Lifecycle::Suspend,
                            SessionEvent::Resume => Lifecycle::Resume,
                        },
                        now: self.clock.unix(),
                    });
                }
                UiEvent::DisplayChanged => self.relayout_requested = true,
                UiEvent::TrayMenu => {
                    if let Some(ev) = self.open_tray_menu() {
                        events.push(ev);
                    }
                }
                UiEvent::OpenSettings => {
                    if let Some(ev) = self.open_settings() {
                        events.push(ev);
                    }
                }
            }
        }
        self.push_drag_delta(&mut events, delta);
        events
    }

    pub(super) fn push_drag_delta(&self, events: &mut Vec<Event>, delta: Option<(i32, i32)>) {
        if let (Some(anchor), Some((x, y))) = (self.drag_anchor, delta) {
            events.push(Event::DragDelta {
                dx: x - anchor.0,
                dy: y - anchor.1,
            });
        }
    }

    pub(super) fn answer_control(&mut self, control_rx: &Receiver<ControlRequest>) {
        while let Ok(request) = control_rx.try_recv() {
            if request
                .state
                .compare_exchange(
                    super::REQ_PENDING,
                    super::REQ_CLAIMED,
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                )
                .is_err()
            {
                self.logger.warn(
                    "control",
                    &format!("控制请求已超时放弃，跳过执行：{}", brief(&request.line)),
                );
                continue;
            }
            let reply = match control::parse(&request.line) {
                Ok(control) => control::handle(self, control),
                Err(message) => control::error(&message),
            };
            if request.reply.send(reply.to_string()).is_err() {
                // 管道线程等满超时已经回过“主循环超时未回应”，这句没人收了。请求照样办过了，
                // 留一句才对得上账：主循环被菜单或等锁卡住的那几秒里命令行看到的是失败，stop 其实已经生效。
                self.logger.warn(
                    "control",
                    &format!(
                        "控制请求办完了但没人收回复，命令行那边已经按超时回去：{}",
                        brief(&request.line)
                    ),
                );
            }
        }
    }

    /// 执行一个效果。失败会向上传，由主循环决定是忍还是退。
    pub(super) fn execute(&mut self, effect: Effect) -> io::Result<()> {
        match effect {
            Effect::Log {
                level,
                target,
                message,
            } => self.logger.log(level, &target, &message),
            Effect::Quit { code } => self.exit_code = Some(code),
            Effect::MoveWindow { pos } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.move_to(pos)?;
                }
                self.follow_monitor(false)?;
            }
            Effect::SetClickThrough { on } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.set_click_through(on)?;
                }
            }
            Effect::CaptureMouse { on } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.capture_mouse(on);
                }
            }
            Effect::Present => {
                let now = self.clock.mono();
                // 说了什么、换了什么行为都记一笔，事后从日志就能复盘猫做过什么。
                let speech = self.world.speech(now).map(str::to_string);
                if speech != self.last_speech {
                    if let Some(text) = &speech {
                        self.logger.info("say", text);
                    }
                    self.last_speech = speech;
                }
                let behavior = self.world.behavior();
                if Some(behavior) != self.last_behavior {
                    self.logger.info("behavior", behavior.label());
                    self.last_behavior = Some(behavior);
                }
                let rig = self.world.rig_pose(now);
                self.frame = render_rig(self, &rig)?;
                self.frames += 1;
                self.fps_window_frames += 1;
                let elapsed = now.0.saturating_sub(self.fps_window_start.0);
                if elapsed >= 500 {
                    self.current_fps = (self.fps_window_frames as f32) * 1000.0 / (elapsed as f32);
                    self.fps_window_start = now;
                    self.fps_window_frames = 0;
                }
                if let Some(surface) = self.surface.as_mut() {
                    surface.present(&self.frame)?;
                }
            }
            Effect::RecordUsage(span) => {
                if let Some(log) = self.usage_log.as_mut() {
                    // 单条写失败只记日志，不影响主循环。
                    if let Err(e) = log.append(&span, self.platform.local_offset_secs(span.start)) {
                        self.logger.warn("usage", &format!("焦点时段没写进盘：{e}"));
                    }
                }
            }
            Effect::Speak { reason, text, ms } => {
                // 规则版的话已经生效。先问一圈 mod，有改写就换掉屏幕上那句，下一帧上屏前就换完；
                // 再把这件事交给大模型，它可能想再换个说法或顺手做点什么。它被告知的规则版的话是改写后的。
                let text = match self.mod_speech(&reason, &text) {
                    Some(rewritten) => {
                        // 改写的话可能比规则版长得多，规则版那句只有三秒时读不完。至少给五秒，
                        // 与大模型换说法时同一个下限。
                        self.world.say(
                            rewritten.clone(),
                            self.clock.mono(),
                            ms.max(MOD_REWRITE_MIN_MS),
                        );
                        rewritten
                    }
                    None => text,
                };
                // 本地时间要先取出来：它借的是整个 self，与借脑子的那一下冲突。
                let local = self.local_now();
                if let Some(brain) = self.brain.as_mut() {
                    let asked = brain.ask(
                        &self.world,
                        local,
                        brain::Ask::React {
                            reason,
                            fallback: text,
                            ms,
                        },
                    );
                    if !asked {
                        if brain.is_dead() {
                            self.logger.warn("llm", "大模型工作线程没了，这件事不问了");
                        } else {
                            // Info 不是 Debug：查“猫怎么没接话”时要看得见。
                            self.logger
                                .info("llm", "上一件同类的事还没想完，这件不问了");
                        }
                    }
                }
            }
            Effect::ShowMenu => {
                let opened = std::time::Instant::now();
                let picked = match self.surface.as_mut() {
                    Some(surface) => surface.popup_menu(MENU_ITEMS)?,
                    None => None,
                };
                self.modal_time += opened.elapsed();
                if let Some(item) = picked {
                    for effect in self.world.handle(Event::Menu {
                        item,
                        now: self.clock.mono(),
                    }) {
                        self.execute(effect)?;
                    }
                }
            }
            Effect::ShowDebug => {
                if let Err(e) = self.platform.toggle_debug_window() {
                    self.logger.warn("debug", &format!("切换调试面板失败：{e}"));
                } else {
                    self.maybe_update_debug_window(self.clock.mono(), true);
                }
            }
            Effect::ShowSettings => {
                if let Some(ev) = self.open_settings() {
                    for effect in self.world.handle(ev) {
                        self.execute(effect)?;
                    }
                }
            }
            Effect::ReplayOnboard => {
                let now = self.clock.mono();
                let name = self.persona.name.clone();
                self.pending_onboard_call = None;
                for effect in self.world.handle(Event::OnboardStart {
                    act: whisker_core::onboard::OnboardAct::Package,
                    replay: true,
                    name,
                    now,
                }) {
                    self.execute(effect)?;
                }
            }
            Effect::OnboardProgress(flags) => {
                let progress = crate::onboard::Progress {
                    calmed: flags.calmed,
                    named: flags.named,
                    called: flags.called,
                    done: flags.done,
                };
                if let Err(e) = progress.save(&self.dirs) {
                    self.logger
                        .warn("onboard", &format!("保存开箱进度失败：{e}"));
                }
            }
            Effect::OnboardSaveName { name } => {
                if let Err(e) = crate::onboard::save_name(&self.dirs, &name) {
                    self.logger.warn("onboard", &format!("保存猫名失败：{e}"));
                } else {
                    self.persona.name = name;
                }
            }
            Effect::OnboardSaveLlm => {
                if let Some((_, call)) = self.pending_onboard_call.take() {
                    if let Err(e) = crate::onboard::save_llm(&self.dirs, &call) {
                        self.logger
                            .warn("onboard", &format!("保存大模型配置失败：{e}"));
                    } else {
                        self.reload_llm();
                    }
                }
            }
        }
        Ok(())
    }

    /// 仅在调试窗口显示时按约 4Hz 推送实时快照；刚打开时强制立刻推送一次。
    pub(super) fn maybe_update_debug_window(
        &mut self,
        now: whisker_core::time::MonoMs,
        force: bool,
    ) {
        if !self.platform.is_debug_window_open() {
            return;
        }
        if !force && now.0.saturating_sub(self.last_debug_push.0) < 250 {
            return;
        }
        self.last_debug_push = now;
        let needs = self.world.needs();
        let p = self.world.personality();
        let pose = self.world.pose(now);
        let mode = match pose.mode {
            whisker_core::pose::BodyMode::Stand => "站姿",
            whisker_core::pose::BodyMode::Sit => "坐姿",
            whisker_core::pose::BodyMode::Lie => "趴姿",
        };
        let perc = self.world.perception();
        let mem = self.platform.memory().ok();
        let snap = whisker_platform::debug::DebugSnapshot {
            id: self.id.clone(),
            behavior: self.world.behavior().label().to_string(),
            mode: mode.to_string(),
            fps: self.current_fps,
            pos: (self.world.pos.x, self.world.pos.y),
            scale: self.scale,
            hunger: needs.hunger,
            thirst: needs.thirst,
            fatigue: needs.fatigue,
            fatness: needs.weight,
            health: needs.health,
            muscle: needs.muscle,
            happiness: needs.happiness,
            mood: self.world.mood(),
            body_weight_kg: needs.body_weight_kg(),
            personality_label: p.label().to_string(),
            lively: p.lively,
            affectionate: p.affectionate,
            curious: p.curious,
            chill: p.chill,
            presence: perc.presence.label().to_string(),
            work_minutes: self.world.work_ms() / 60_000,
            focus_app: perc.focus.as_ref().map(|f| f.app.clone()),
            cover_phase: self.world.cover_phase().label().to_string(),
            peers: self.world.peers().len(),
            working_set_mb: mem
                .as_ref()
                .map(|m| m.working_set_bytes as f32 / (1024.0 * 1024.0)),
            private_mb: mem
                .as_ref()
                .map(|m| m.private_bytes as f32 / (1024.0 * 1024.0)),
        };
        self.platform.update_debug_window(&snap);
    }

    /// 托盘右键菜单：调试面板、设置、新开一只猫、退出。
    fn open_tray_menu(&mut self) -> Option<Event> {
        const TRAY_ITEMS: &[&str] = &["调试面板…", "设置…", "新开一只猫", "退出 VooCat"];
        let opened = std::time::Instant::now();
        let picked = match self.surface.as_mut() {
            Some(surface) => surface.popup_menu(TRAY_ITEMS).ok().flatten(),
            None => None,
        };
        self.modal_time += opened.elapsed();
        match picked {
            Some(0) => {
                if let Err(e) = self.platform.toggle_debug_window() {
                    self.logger.warn("debug", &format!("切换调试面板失败：{e}"));
                } else {
                    self.maybe_update_debug_window(self.clock.mono(), true);
                }
                None
            }
            Some(1) => self.open_settings(),
            Some(2) => {
                self.start_new_instance();
                None
            }
            Some(3) => Some(Event::Quit {
                reason: "托盘菜单退出".into(),
            }),
            _ => None,
        }
    }

    /// 拉起下一只未占用的宠物实例。
    fn start_new_instance(&mut self) {
        let next_id = crate::instances::next_instance_id(&self.dirs, Some(&self.id));
        match crate::instances::spawn_instance(&next_id) {
            Ok(()) => self.logger.info("run", &format!("已拉起新实例 {next_id}")),
            Err(e) => self
                .logger
                .warn("run", &format!("拉起新实例 {next_id} 失败：{e}")),
        }
    }

    /// 打开原生设置面板，保存后落盘并热重载。
    fn open_settings(&mut self) -> Option<Event> {
        let view = crate::settings::build_view(
            &self.dirs,
            self.platform.as_ref(),
            &self.settings,
            &self.id,
        );
        let opened = std::time::Instant::now();
        let patch = match self.platform.open_settings_dialog(&view) {
            Ok(patch) => patch,
            Err(e) => {
                self.modal_time += opened.elapsed();
                self.logger
                    .warn("settings", &format!("打开设置面板失败：{e}"));
                return None;
            }
        };
        self.modal_time += opened.elapsed();
        let patch = patch?;
        let outcome = crate::settings::apply_patch(&self.dirs, self.platform.as_ref(), &patch);
        self.settings = outcome.settings;
        for w in outcome.warnings {
            self.logger.warn("settings", &w);
        }
        if outcome.llm_changed {
            self.reload_llm();
        }
        if outcome.reminders_changed
            && let Err(e) = self.reload_reminders()
        {
            self.logger
                .warn("settings", &format!("重读提醒表失败：{e}"));
        }
        if patch.start_new_instance {
            self.start_new_instance();
        }
        let mut quit_self = false;
        for stop_id in &patch.stop_instance_ids {
            if stop_id == &self.id {
                quit_self = true;
            } else if let Err(e) = crate::instances::stop_instance(self.platform.as_ref(), stop_id)
            {
                self.logger
                    .warn("settings", &format!("停止实例 {stop_id} 失败：{e}"));
            }
        }
        quit_self.then(|| Event::Quit {
            reason: "设置面板停止实例".into(),
        })
    }

    /// 重新读 `settings.toml`。
    pub(super) fn reload_settings(&mut self) -> io::Result<()> {
        self.settings = crate::settings::load(&self.dirs)?;
        self.logger.info(
            "settings",
            &format!(
                "载入设置：音量 {}% 静音 {}",
                self.settings.volume, self.settings.muted
            ),
        );
        Ok(())
    }

    /// 重新读 `llm.toml` 并按最新配置切换或关闭大模型工作线程，保留现有记忆。
    pub(super) fn reload_llm(&mut self) {
        let memory = match self.brain.take() {
            Some(brain) => brain.memory,
            None => std::mem::take(&mut self.memory_without_brain),
        };
        match crate::llm_config::choose(&self.dirs) {
            Ok(crate::llm_config::Choice::Ready(llm)) => {
                let described = llm.describe();
                let started = whisker_llm::Client::new(super::BRAIN_READ_TIMEOUT)
                    .map_err(|e| e.to_string())
                    .and_then(|client| {
                        brain::Brain::start(
                            client,
                            llm.provider,
                            memory.clone(),
                            self.persona.clone(),
                        )
                        .map_err(|e| e.to_string())
                    });
                match started {
                    Ok(brain) => {
                        self.logger
                            .info("settings", &format!("大模型已热重载：{described}"));
                        self.brain = Some(brain);
                        self.sync_mod_context();
                    }
                    Err(e) => {
                        self.logger
                            .warn("settings", &format!("热重载大模型失败，退回规则版：{e}"));
                        self.memory_without_brain = memory;
                    }
                }
            }
            Ok(crate::llm_config::Choice::Disabled | crate::llm_config::Choice::Missing) => {
                self.logger.info("settings", "大模型已关闭，切回规则版");
                self.memory_without_brain = memory;
            }
            Err(e) => {
                self.logger
                    .warn("settings", &format!("重读大模型配置失败，退回规则版：{e}"));
                self.memory_without_brain = memory;
            }
        }
    }

    /// 显示器分辨率或缩放变了。手里的显示器列表是启动时抄的，先重新枚举再布局，
    /// 否则窗口还按旧的工作区被夹着，分辨率变小后可能整只留在屏幕外。
    pub(super) fn monitors_changed(&mut self) -> io::Result<()> {
        match self.platform.monitors() {
            Ok(list) if !list.is_empty() => self.monitors = list,
            Ok(_) => self.logger.warn("run", "显示器一枚都没有，沿用原来的列表"),
            Err(e) => self
                .logger
                .warn("run", &format!("重新枚举显示器失败，沿用原来的列表：{e}")),
        }
        self.follow_monitor(true)
    }

    /// 窗口挪了之后看它是否换了显示器，或者所在显示器的 DPI 变了。
    /// `force` 为真时即使都没变也重新布局，显示器本身变了的时候用。
    pub(super) fn follow_monitor(&mut self, force: bool) -> io::Result<()> {
        let center = self.world.rect().center();
        let index = Monitor::index_containing(&self.monitors, center).unwrap_or(self.monitor);
        let dpi = match self.surface.as_ref() {
            Some(surface) => surface.dpi_scale(),
            None => self.scale,
        };
        let dpi_changed = !self.scale_pinned && (dpi - self.scale).abs() > 0.01;
        if index == self.monitor && !dpi_changed && !force {
            return Ok(());
        }
        self.monitor = index;
        if dpi_changed {
            let prev_scale = self.scale;
            self.scale = dpi;
            // 跨不同缩放的显示器拖拽时，按新旧倍率等比换算锚点，避免窗口相对光标跳变。
            if let Some((ax, ay)) = self.drag_anchor
                && prev_scale > 0.0
            {
                let ratio = dpi / prev_scale;
                self.drag_anchor = Some((
                    (ax as f32 * ratio).round() as i32,
                    (ay as f32 * ratio).round() as i32,
                ));
            }
            self.logger.info("run", &format!("缩放变为 {:.2}", dpi));
        }
        self.relayout()
    }

    /// 把当前的窗口尺寸、可活动范围、头部位置告诉内核。
    pub(super) fn relayout(&mut self) -> io::Result<()> {
        let probe = render_rig(self, &self.world.rig_pose(self.clock.mono()))?;
        let size = Point::new(probe.width as i32, probe.height as i32);
        // 每块屏的工作区都交给内核。可活动范围是它们的并集，猫才能被拖到副屏去；
        // 地面线按窗口所在的那块屏算，否则拖到矮屏上会走到屏幕下面。
        let areas: Vec<Rect> = self
            .monitors
            .iter()
            .map(|m| m.work)
            .filter(|work| work.w > 0 && work.h > 0)
            .collect();
        let work = areas
            .iter()
            .copied()
            .reduce(Rect::union)
            .unwrap_or_default();
        // 头在窗口里的位置：猫那块区域上方还留着放气泡的 96。
        let head_offset = Point::new(
            (HEAD_CENTER.0 * self.scale).round() as i32,
            ((CAT_TOP + HEAD_CENTER.1) * self.scale).round() as i32,
        );
        self.feed(vec![Event::Layout {
            size,
            work,
            areas,
            head_offset,
            scale: self.scale,
        }])
    }

    /// 载入上次的存档。数值与心思进度还原，不在的这段时间猫当成睡了一觉补上；
    /// 电脑重启过的话再补一个开机信号，心思会说早上好。
    /// `pos` 是命令行给的位置，给了就压过存档里的，与开窗时的优先级一致。
    pub(super) fn load_saved(
        &mut self,
        saved: Option<&crate::profile::Profile>,
        pos: Option<(i32, i32)>,
    ) -> io::Result<()> {
        let Some(saved) = saved else {
            return Ok(());
        };
        let mut snapshot = saved.to_snapshot(self.world.personality());
        if let Some((x, y)) = pos {
            snapshot.pos = Point::new(x, y);
        }
        let before = self.world.pos;
        self.world.restore(snapshot);
        // restore 只改内核里的位置，窗口还停在 relayout 放下的地方，比如存档位置在副屏时被夹到主屏边缘。
        // 位置真变了就再布局一次，让 MoveWindow 跟上；否则命中测试与穿透都按一个看不见的矩形算，
        // 猫第一次走动时窗口会突然跳走。
        if self.world.pos != before {
            self.relayout()?;
        }
        let now = self.clock.unix();
        let elapsed = now.0.saturating_sub(saved.saved_at);
        self.feed(vec![Event::CatchUp {
            elapsed_ms: elapsed,
        }])?;
        // 平台给的开机时刻是 now 减开机以来的滴答数，Windows 的滴答数连睡眠时间一起算，
        // 所以睡醒不会误判成重启。两次启动之间系统时间被往前调了才会误判，代价只是多一句早上好。
        let rebooted = self
            .platform
            .boot_time()
            .map(|boot| boot.0 > saved.saved_at)
            .unwrap_or(false);
        if rebooted {
            self.feed(vec![Event::Lifecycle {
                what: Lifecycle::Boot,
                now,
            }])?;
        }
        // 版本对不上不拦，多半是换了新旧版本：旧程序读新文件会少认几个字段，留一句日志方便查“猫怎么忘了”。
        let version_note = if saved.version != crate::profile::VERSION {
            format!(
                "，档案版本 {}，当前 {}",
                saved.version,
                crate::profile::VERSION
            )
        } else {
            String::new()
        };
        self.logger.info(
            "run",
            &format!(
                "载入档案：离线 {} 分钟{}{version_note}",
                elapsed / 60_000,
                if rebooted { "，电脑重启过" } else { "" }
            ),
        );
        Ok(())
    }

    /// 把数值、位置与心思进度写进档案。
    pub(super) fn save_profile(&mut self) {
        self.last_save = self.clock.mono();
        let mut profile =
            crate::profile::Profile::from_snapshot(&self.world.snapshot(), self.clock.unix());
        // 记忆跟着档案走，没配大模型时也存在。
        profile.memory = match self.brain.as_ref() {
            Some(brain) => brain.memory.notes.clone(),
            None => self.memory_without_brain.notes.clone(),
        };
        if let Err(e) = crate::profile::save(&self.profile_path, &profile) {
            self.logger.warn("run", &format!("档案没写进去：{e}"));
        }
    }

    /// 重新读提醒表。命令行改完提醒后通过控制通道叫实例调它。
    pub(super) fn reload_reminders(&mut self) -> io::Result<()> {
        let entries = crate::reminders::load(&self.reminders_path)?;
        let list: Vec<_> = entries.iter().map(|e| e.to_reminder()).collect();
        self.logger
            .info("run", &format!("载入 {} 条手动提醒", list.len()));
        self.feed(vec![Event::Reminders(list)])
    }

    /// 大模型的结果回来了：执行它要做的工具，用它的话换掉规则版的话；失败按结果表说并控频。
    pub(super) fn poll_brain(&mut self) {
        let outcomes = match self.brain.as_mut() {
            Some(brain) => brain.poll(),
            None => return,
        };
        for outcome in outcomes {
            match outcome.result {
                Ok(result) => self.use_brain_reply(outcome.ask, result),
                Err(e) => self.handle_brain_failure(outcome.ask, &e),
            }
        }
    }

    /// 大模型失败时的基础回应：按与开箱第四幕共用的结果表说，反应受频率控制，聊天必答。
    fn handle_brain_failure(&mut self, ask: brain::Ask, e: &whisker_llm::client::LlmError) {
        let kind = crate::llm_fail::CallFailure::from_error(e);
        let now = self.clock.mono();
        match ask {
            brain::Ask::React { fallback, .. } => {
                self.logger
                    .warn("llm", &format!("大模型没回话，规则版的话已经说了：{e}"));
                if !self.llm_fail.should_announce_react(kind, now) {
                    return;
                }
                let rule_line = fit_speech(fallback.trim());
                if self
                    .world
                    .speech(now)
                    .is_some_and(|showing| showing != rule_line)
                {
                    self.logger
                        .info("llm", "气泡里正说着别的，这次大模型失败先不插嘴");
                    return;
                }
                self.llm_fail.mark_announced(kind, now);
                self.world
                    .say(kind.line(), now, crate::llm_fail::FAILURE_SPEECH_MS);
            }
            brain::Ask::Chat { .. } => {
                self.logger
                    .warn("llm", &format!("大模型没回话，主人这句没答上：{e}"));
                let line = self.llm_fail.on_chat_failure(kind, now);
                self.world
                    .say(line, now, crate::llm_fail::FAILURE_SPEECH_MS);
            }
        }
    }

    pub(super) fn use_brain_reply(&mut self, ask: brain::Ask, result: whisker_llm::ChatOutcome) {
        let mut done: Vec<&str> = Vec::new();
        let skipped = result
            .tool_calls
            .len()
            .saturating_sub(MAX_TOOL_CALLS_PER_REPLY);
        for call in result.tool_calls.iter().take(MAX_TOOL_CALLS_PER_REPLY) {
            let name = call.function.name.as_str();
            // 同一种动作一轮只做一次：模型一轮里连叫十次 eat，数值夹住了，体重却一口涨五点。
            // 模型看不到工具的结果，拦下的只记进日志。记事与加提醒每一份参数都不一样，不受这条管，
            // 只受下面那个一轮总数的上限管。
            let body = BODY_TOOLS.contains(&name);
            let repeated = body && done.contains(&name);
            if body && !repeated {
                done.push(name);
            }
            let note = if repeated {
                "这一轮已经做过，不重复".to_string()
            } else {
                self.run_tool(name, call.arguments_json())
            };
            self.logger.info(
                "tool",
                &format!(
                    "{} {} {}",
                    call.function.name, call.function.arguments, note
                ),
            );
        }
        if skipped > 0 {
            self.logger.warn(
                "tool",
                &format!(
                    "这一轮回了 {} 个工具调用，只做前 {MAX_TOOL_CALLS_PER_REPLY} 个，其余 {skipped} 个不做",
                    result.tool_calls.len()
                ),
            );
        }
        let text = brain::clean_speech(&result.content);
        let now = self.clock.mono();
        match ask {
            brain::Ask::React { fallback, ms, .. } => {
                let rule_line = fit_speech(fallback.trim());
                let same_or_empty = text.is_empty() || fit_speech(&text) == rule_line;
                if same_or_empty && !self.llm_fail.needs_recovery() {
                    return;
                }
                // 气泡里正说着别的：mod 的话、对主人的回答，或者另一次回复。这句改写晚到了，
                // 顶掉它就等于把那句吞了，宁可不说。待恢复标记此时不消费，留到下次真正开口再报。
                if self
                    .world
                    .speech(now)
                    .is_some_and(|showing| showing != rule_line)
                {
                    if !same_or_empty {
                        self.logger.info(
                            "llm",
                            &format!("气泡里正说着别的，这句换说法就不说了：{text}"),
                        );
                    }
                    return;
                }
                let recovered = self.llm_fail.on_success();
                let spoken = match (recovered, same_or_empty) {
                    (Some(prefix), true) => prefix.to_string(),
                    (Some(prefix), false) => format!("{prefix}{text}"),
                    (None, false) => text,
                    (None, true) => return,
                };
                // 规则版的短话只有三秒，模型换的说法更长，又隔了几秒才到，至少给人五秒读完。
                self.world.say(spoken, now, ms.max(5000));
            }
            brain::Ask::Chat { text: user } => {
                // 空文本且没调任何工具时不算有效恢复，不把“接通了”与“走神了”拼在一起。
                if text.is_empty() {
                    let reply = if !result.tool_calls.is_empty()
                        && let Some(recovered) = self.llm_fail.on_success()
                    {
                        recovered.to_string()
                    } else {
                        "喵……我刚刚走神了。".to_string()
                    };
                    self.world.say(reply.clone(), now, 6000);
                    if let Some(brain) = self.brain.as_mut() {
                        brain.remember_turn(user, reply);
                    }
                    return;
                }
                let spoken = match self.llm_fail.on_success() {
                    Some(prefix) => format!("{prefix}{text}"),
                    None => text.clone(),
                };
                self.world.say(spoken, now, 6000);
                if let Some(brain) = self.brain.as_mut() {
                    brain.remember_turn(user, text);
                }
            }
        }
    }

    /// 执行一个工具。返回给日志看的一句话。
    pub(super) fn run_tool(&mut self, name: &str, args: Option<serde_json::Value>) -> String {
        use whisker_core::{behavior::Behavior, event::Event, stats::Action};
        let args = args.unwrap_or(serde_json::Value::Null);
        match name {
            // 名单要与 `BODY_TOOLS` 一致。
            "stretch" | "pounce" | "drink" | "eat" => {
                // 伸懒腰与规则版的久坐提醒一致：动画加数值，不只是摆个样子。
                let now = self.clock.mono();
                let (events, done): (Vec<Event>, &str) = match name {
                    "stretch" => (
                        vec![
                            Event::Action(Action::Stretch),
                            Event::Perform {
                                behavior: Behavior::Stretch,
                                now,
                            },
                        ],
                        "伸了个懒腰",
                    ),
                    "pounce" => (
                        vec![Event::Perform {
                            behavior: Behavior::Pounce,
                            now,
                        }],
                        "扑了一下",
                    ),
                    "drink" => (vec![Event::Action(Action::Drink)], "喝了口"),
                    _ => (vec![Event::Action(Action::Eat)], "吃了口"),
                };
                match self.feed(events) {
                    Ok(()) => done.to_string(),
                    Err(e) => format!("没做成：{e}"),
                }
            }
            "remember" => {
                let Some(note) = args.get("note").and_then(serde_json::Value::as_str) else {
                    return "没给 note".into();
                };
                match self.brain.as_mut() {
                    Some(brain) => {
                        brain.memory.remember(note);
                        format!("记下了，现在 {} 条", brain.memory.notes.len())
                    }
                    None => "没有脑子".into(),
                }
            }
            "forget" => {
                let Some(needle) = args.get("needle").and_then(serde_json::Value::as_str) else {
                    return "没给 needle".into();
                };
                match self.brain.as_mut().map(|b| b.memory.forget(needle)) {
                    Some(true) => "忘掉了".into(),
                    Some(false) => "没有匹配的记忆".into(),
                    None => "没有脑子".into(),
                }
            }
            "set_reminder" => self.tool_set_reminder(&args),
            // 带 mod 前缀的交给 mod，验参数、执行都是它的事。
            other => match self.mod_tool(other, args) {
                Some(Ok(count)) => format!("{other} 交出 {count} 件事"),
                Some(Err(e)) => format!("没做成：{e}"),
                None => format!("不认识工具 {other}"),
            },
        }
    }

    /// 加一条定时提醒，写字盘在后台线程。参数逐个验，哪个不对说哪个。
    /// mod 的 `voocat.set_reminder` 也走这里：沙箱那边验过一遍，边界上再验一遍不亏。
    pub(super) fn tool_set_reminder(&mut self, args: &serde_json::Value) -> String {
        let Some(text) = args
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(crate::reminders::clean_text)
            .filter(|t| !t.is_empty())
        else {
            return "没给 text".into();
        };
        // 写盘时超长的话会被截掉。这里先拦下，日志里才查得出这条提醒为什么短了一截。
        if text.chars().count() > crate::reminders::MAX_TEXT_CHARS {
            return format!(
                "text 太长了，最多 {} 个字",
                crate::reminders::MAX_TEXT_CHARS
            );
        }
        let Some(minutes) = args
            .get("every_minutes")
            .and_then(serde_json::Value::as_u64)
            .filter(|m| (5..=60 * 24).contains(m))
        else {
            return "every_minutes 要在 5 到 1440 之间".into();
        };
        let clock = |key: &str| -> Result<Option<u32>, String> {
            match args.get(key).and_then(serde_json::Value::as_str) {
                None => Ok(None),
                Some(text) => crate::reminders::parse_clock(text)
                    .map(Some)
                    .ok_or_else(|| format!("{key} 不是 9:00 这样的时间")),
            }
        };
        // 时间写错了要说出是哪个字段，不能笼统地说要一起给。
        let from = match clock("from") {
            Ok(value) => value,
            Err(message) => return message,
        };
        let to = match clock("to") {
            Ok(value) => value,
            Err(message) => return message,
        };
        if from.is_some() != to.is_some() {
            return "from 与 to 要一起给，形如 9:00".into();
        }
        // 读、改、写都在锁里，与命令行 reminder add 排队，谁也不盖掉谁。编号由 fresh_id 在锁里
        // 看着盘上的表来定：模型看不到工具的结果，“撞上了稍后再试”等于这条提醒悄悄丢了。
        // 等锁最多 3 秒，所以放到后台线程去，写好了 `poll_worker` 收尾。
        let draft = super::worker::ReminderDraft {
            text,
            every_minutes: minutes,
            from,
            to,
        };
        match self.worker.as_ref() {
            Some(worker) if worker.add_reminder(self.reminders_path.clone(), draft) => {
                "提醒在后台写，写好了会重读提醒表".into()
            }
            _ => "后台线程不在，提醒没写".into(),
        }
    }

    /// 后台线程做完的活收尾。主循环每拍调一次。
    pub(super) fn poll_worker(&mut self) {
        let outcomes = match self.worker.as_mut() {
            Some(worker) => worker.poll(),
            None => return,
        };
        for done in outcomes {
            match done {
                super::worker::SideDone::ReminderAdded(Ok(id)) => {
                    let note = match self.reload_reminders() {
                        Ok(()) => format!("加了一条提醒 {id}"),
                        Err(e) => format!("提醒 {id} 存下了但重读失败：{e}"),
                    };
                    self.logger.info("tool", &format!("set_reminder {note}"));
                }
                super::worker::SideDone::ReminderAdded(Err(e)) => {
                    self.logger
                        .warn("tool", &format!("set_reminder 没写进去：{e}"));
                }
                super::worker::SideDone::LlmPinged { req_id, result } => {
                    let matched = self
                        .pending_onboard_call
                        .as_ref()
                        .is_some_and(|(id, _)| *id == req_id);
                    if !matched {
                        continue;
                    }
                    let outcome = crate::onboard::evaluate_ping(
                        result.as_ref().map(|_| ()),
                        &self.persona.name,
                    );
                    let (passed, ask_keep, line) = match outcome {
                        crate::onboard::CallOutcome::Passed { line } => (true, false, line),
                        crate::onboard::CallOutcome::AskKeep { line } => {
                            (false, true, line.to_string())
                        }
                        crate::onboard::CallOutcome::Failed { line } => {
                            (false, false, line.to_string())
                        }
                    };
                    if !passed && !ask_keep {
                        self.pending_onboard_call = None;
                    }
                    if let Err(e) = self.feed(vec![Event::OnboardInput {
                        input: whisker_core::onboard::OnboardInput::CallPingResult {
                            passed,
                            ask_keep,
                            line,
                        },
                    }]) {
                        self.logger
                            .warn("onboard", &format!("处理探活结果出错：{e}"));
                    }
                }
            }
        }
    }

    /// 把平台开箱输入窗的动作转成内核输入。
    pub(super) fn poll_onboard_ui(&mut self) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        use whisker_platform::onboard::OnboardUiAction;
        let actions = self.platform.drain_onboard_ui_actions();
        for action in actions {
            match action {
                OnboardUiAction::NameFocus => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::FocusNameplate,
                    }])?;
                }
                OnboardUiAction::NameChanged(raw) => {
                    self.submit_onboard_name(&raw, false)?;
                }
                OnboardUiAction::NameConfirm(raw) => {
                    self.submit_onboard_name(&raw, true)?;
                }
                OnboardUiAction::NameSkip => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::SkipName,
                    }])?;
                }
                OnboardUiAction::CallSubmit {
                    planet,
                    key,
                    base_url,
                    model,
                } => {
                    let Some(planet) = crate::onboard::Planet::parse(&planet) else {
                        self.feed(vec![Event::OnboardInput {
                            input: OnboardInput::CallValidationError {
                                line: "这颗星球没听过".into(),
                            },
                        }])?;
                        continue;
                    };
                    self.submit_onboard_call(crate::onboard::Call {
                        planet,
                        key,
                        base_url,
                        model,
                    })?;
                }
                OnboardUiAction::CallKeep => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::CallKeep,
                    }])?;
                }
                OnboardUiAction::CallSkip => {
                    self.pending_onboard_call = None;
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::CallSkip,
                    }])?;
                }
            }
        }
        Ok(())
    }

    /// 校验第三幕名字输入并喂给状态机（Win32 输入框与 `sim-text` 共用）。
    pub(super) fn submit_onboard_name(&mut self, raw: &str, confirm: bool) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        match crate::onboard::check_name(raw, self.font.as_ref()) {
            Ok(clean) => {
                if confirm {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::ConfirmName { name: clean },
                    }])
                } else {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::SetNameText {
                            text: clean,
                            error_line: None,
                        },
                    }])
                }
            }
            Err(problem) => {
                let error_line = problem.line().map(str::to_string);
                let text = if matches!(problem, crate::onboard::NameProblem::Empty) {
                    String::new()
                } else {
                    raw.trim().to_string()
                };
                self.feed(vec![Event::OnboardInput {
                    input: OnboardInput::SetNameText { text, error_line },
                }])
            }
        }
    }

    /// 校验第四幕呼叫表单并投递后台探活（Win32 表单与 `sim-call` 共用）。
    pub(super) fn submit_onboard_call(&mut self, call: crate::onboard::Call) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        if self.world.onboard_ui().is_some_and(|u| u.call_busy) {
            return Ok(());
        }
        let provider = match call.to_provider() {
            Ok(provider) => provider,
            Err(line) => {
                return self.feed(vec![Event::OnboardInput {
                    input: OnboardInput::CallValidationError {
                        line: line.to_string(),
                    },
                }]);
            }
        };
        let req_id = self.next_onboard_ping_id;
        self.next_onboard_ping_id = self.next_onboard_ping_id.wrapping_add(1).max(1);
        self.pending_onboard_call = Some((req_id, call));
        self.feed(vec![Event::OnboardInput {
            input: OnboardInput::CallStart,
        }])?;
        let queued = self
            .worker
            .as_ref()
            .is_some_and(|w| w.ping_llm(req_id, provider));
        if !queued {
            self.pending_onboard_call = None;
            self.feed(vec![Event::OnboardInput {
                input: OnboardInput::CallPingResult {
                    passed: false,
                    ask_keep: false,
                    line: "后台线程不在，呼叫发不出去".into(),
                },
            }])?;
        }
        Ok(())
    }

    /// 把内核开箱 UI 快照同步到平台层输入窗，状态没变就不重刷。
    pub(super) fn sync_onboard_ui(&mut self) {
        use whisker_core::onboard::OnboardAct;
        use whisker_platform::onboard::OnboardUiMode;
        if !self.world.is_onboarding() {
            self.pending_onboard_call = None;
        }
        let desired = match self.world.onboard_ui() {
            Some(snap) if snap.act == OnboardAct::Nameplate => OnboardUiMode::Nameplate {
                hint: snap.hint,
                anchor: self.world.pos,
            },
            Some(snap) if snap.act == OnboardAct::Call => OnboardUiMode::Call {
                busy: snap.call_busy,
                ask_keep: snap.call_ask_keep,
                hint: snap.hint,
                anchor: self.world.pos,
            },
            _ => OnboardUiMode::Hidden,
        };
        if desired != self.last_onboard_ui {
            self.platform.sync_onboard_ui(&desired);
            self.last_onboard_ui = desired;
        }
    }

    /// 这一轮主循环用得太久就把钩子重装一遍。低级键鼠钩子的回调跑在这个线程上，
    /// 线程停顿超过系统的超时，Windows 会悄悄把钩子摘掉，不报错，猫从此收不到键鼠。
    /// 菜单开着的时间不算：模态循环里消息照常派发，钩子照常被调。
    pub(super) fn rearm_after_stall(&mut self, turn: std::time::Duration) {
        let busy = turn.saturating_sub(self.modal_time);
        if busy < super::STALL_WARN {
            return;
        }
        self.logger.warn(
            "run",
            &format!("主循环这一轮卡了 {} 毫秒", busy.as_millis()),
        );
        if let Some(surface) = self.surface.as_mut()
            && let Err(e) = surface.rearm_sensors()
        {
            self.logger
                .warn("run", &format!("钩子重装失败，猫可能收不到键鼠：{e}"));
        }
    }
}
