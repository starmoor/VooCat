//! 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。

use std::{io, sync::mpsc::Receiver};

use whisker_core::{
    behavior::Behavior,
    effect::Effect,
    event::Event,
    gaze::CoverPhase,
    geom::{Point, Rect},
    mind::SpeakTier,
    perceive::Lifecycle,
    pose::{CAT_TOP, HEAD_CENTER},
    world::{MENU_ITEMS, fit_speech},
};
use whisker_platform::{
    info::{Monitor, SessionEvent},
    surface::UiEvent,
};

use super::{App, ControlRequest, brain, control, render_rig};

mod brain_io;
mod layout;
mod onboard;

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
                dx: x.saturating_sub(anchor.0),
                dy: y.saturating_sub(anchor.1),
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

    /// 此刻是否允许为 `Flavor` 插曲台词调用 mod 并弹出气泡。
    fn can_show_flavor(&self, now: whisker_core::time::MonoMs) -> bool {
        self.world.speech(now).is_none()
            && self.world.behavior() != Behavior::Sleep
            && self.world.cover_phase() == CoverPhase::Off
            && !self.world.perception().password_focus
            && !self.world.is_onboarding()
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
                if !on {
                    self.drag_anchor = None;
                }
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
                let rig = self.world.rig_pose(self.world.last_tick().unwrap_or(now));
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
                if reason.speak_tier() == SpeakTier::Flavor {
                    let now = self.clock.mono();
                    if self.can_show_flavor(now)
                        && let Some(line) = self.mod_speech(&reason, &text)
                    {
                        let now = self.clock.mono();
                        if self.can_show_flavor(now) {
                            self.world.say(line, now, ms);
                        }
                    }
                    return Ok(());
                }
                if self.world.cover_phase() != CoverPhase::Off
                    || self.world.perception().password_focus
                {
                    return Ok(());
                }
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
                    let now = self.clock.mono();
                    self.feed(vec![Event::Menu { item, now }])?;
                }
            }
            Effect::ShowDebug => self.toggle_debug(),
            Effect::ShowSettings => {
                if let Some(ev) = self.open_settings() {
                    self.feed(vec![ev])?;
                }
            }
            Effect::ReplayOnboard => {
                let now = self.clock.mono();
                let name = self.persona.name.clone();
                self.pending_onboard_call = None;
                self.feed(vec![Event::OnboardStart {
                    act: whisker_core::onboard::OnboardAct::Package,
                    replay: true,
                    name,
                    now,
                }])?;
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

    /// 切换调试面板并在打开后立即推送一帧快照。
    fn toggle_debug(&mut self) {
        if let Err(e) = self.platform.toggle_debug_window() {
            self.logger.warn("debug", &format!("切换调试面板失败：{e}"));
        } else {
            self.maybe_update_debug_window(self.clock.mono(), true);
        }
    }

    /// 托盘右键菜单：调试面板、设置、新开一只猫、退出。
    fn open_tray_menu(&mut self) -> Option<Event> {
        const TRAY_ITEMS: &[&str] = &["调试面板…", "设置…", "新开一只猫", "退出 VooCat"];
        let opened = std::time::Instant::now();
        let picked = match self.surface.as_mut() {
            Some(surface) => match surface.popup_menu(TRAY_ITEMS) {
                Ok(picked) => picked,
                Err(e) => {
                    self.logger.warn("run", &format!("弹出托盘菜单失败：{e}"));
                    None
                }
            },
            None => None,
        };
        self.modal_time += opened.elapsed();
        match picked {
            Some(0) => {
                self.toggle_debug();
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
        let outcome = crate::settings::apply_patch(
            &self.dirs,
            self.platform.as_ref(),
            &self.settings,
            &patch,
        );
        self.settings = outcome.settings;
        self.apply_world_settings();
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

    /// 将当前 `self.settings` 同步到内核；关闭窗顶地形或开启免打扰时若猫站在窗顶则立刻执行下落效果。
    pub(super) fn apply_world_settings(&mut self) {
        self.world.note_mono(self.clock.mono());
        let was_terrain = self.world.window_terrain();
        let was_dnd = self.world.do_not_disturb();
        self.world.set_wander(self.settings.wander);
        self.world.set_gaze_mode(self.settings.gaze_mode);
        let enable_terrain = (!was_terrain && self.settings.window_terrain)
            || (was_dnd && !self.settings.do_not_disturb && self.settings.window_terrain);
        if enable_terrain {
            self.focus_dirty = true;
        }
        if !self.settings.window_terrain || self.settings.do_not_disturb {
            self.reset_fast_poll();
        }
        for effect in self.world.set_window_terrain(self.settings.window_terrain) {
            if let Err(e) = self.execute(effect) {
                self.logger
                    .warn("settings", &format!("应用窗顶地形设置效果失败：{e}"));
            }
        }
        for effect in self.world.set_do_not_disturb(self.settings.do_not_disturb) {
            if let Err(e) = self.execute(effect) {
                self.logger
                    .warn("settings", &format!("应用免打扰设置效果失败：{e}"));
            }
        }
    }

    /// 重新读 `settings.toml`。
    pub(super) fn reload_settings(&mut self) -> io::Result<()> {
        self.settings = crate::settings::load(&self.dirs)?;
        self.apply_world_settings();
        self.logger.info(
            "settings",
            &format!(
                "载入设置：音量 {}% 静音 {} 散步 {} 窗顶地形 {} 免打扰 {} 眼神 {}",
                self.settings.volume,
                self.settings.muted,
                self.settings.wander.as_str(),
                self.settings.window_terrain,
                self.settings.do_not_disturb,
                self.settings.gaze_mode.as_str()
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
                let started =
                    super::spawn_brain(llm.provider, memory.clone(), self.persona.clone());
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
