//! 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。
//! 子模块导航：大模型回包 `brain_io`、调试面板 `debug`、显示器与档案 `layout`、开箱输入窗 `onboard`、设置与大模型热重载 `settings`。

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
    world::fit_speech,
};
use whisker_platform::{
    info::{Monitor, SessionEvent},
    surface::UiEvent,
};

use super::{App, ControlRequest, brain, control, render_rig};

mod brain_io;
mod debug;
mod layout;
pub(super) use debug::DebugTerrainCache;
mod onboard;
mod settings;

pub(super) const BODY_TOOLS: &[&str] = &["stretch", "pounce", "drink", "eat"];
const MOD_REWRITE_MIN_MS: u64 = 5000;
pub(super) const BUILTIN_TOOLS: &[&str] = &[
    "stretch",
    "pounce",
    "drink",
    "eat",
    "remember",
    "forget",
    "set_reminder",
];
pub(super) const MAX_TOOL_CALLS_PER_REPLY: usize = 16;
const REQUEST_BRIEF_CHARS: usize = 120;

/// 控制请求进日志前脱敏并截断，遮蔽 `sim-call` 的 `key` 字段及常见凭据。
fn redact_control_line(brain: Option<&brain::Brain>, line: &str) -> String {
    let masked = match serde_json::from_str::<serde_json::Value>(line) {
        Ok(mut v)
            if v.get("cmd").and_then(serde_json::Value::as_str) == Some("sim-call")
                && v.get("key").is_some() =>
        {
            v["key"] = serde_json::Value::String("<redacted>".into());
            v.to_string()
        }
        _ => line.to_string(),
    };
    brain::sanitize_log(brain, &masked, REQUEST_BRIEF_CHARS)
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
                UiEvent::LeftDoubleClick { x, y } => {
                    let screen_pos = Point::new(
                        self.world.pos.x.saturating_add(x),
                        self.world.pos.y.saturating_add(y),
                    );
                    if self.drag_anchor.is_none()
                        && !self.quick_chat_blocked()
                        && self.on_body(screen_pos)
                    {
                        self.open_quick_chat();
                    } else {
                        self.drag_anchor = Some((x, y));
                        delta = None;
                        events.push(Event::DragStart {
                            pos: Point::new(x, y),
                        });
                    }
                }
                UiEvent::Cursor { x, y } => delta = Some((x, y)),
                UiEvent::LeftUp { .. } => {
                    self.push_drag_delta(&mut events, delta);
                    self.drag_anchor = None;
                    events.push(Event::DragEnd);
                }
                UiEvent::RightUp { .. } => {
                    if self.drag_anchor.is_none() {
                        events.push(Event::MenuRequest);
                    }
                }
                UiEvent::Close => events.push(Event::RequestQuit {
                    reason: "窗口被关闭".into(),
                    now: self.clock.mono(),
                }),
                UiEvent::Shutdown => events.push(Event::Quit {
                    reason: "系统关机或注销".into(),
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
                UiEvent::TrayMenu => events.extend(self.open_tray_menu()),
                UiEvent::OpenSettings => events.extend(self.open_settings()),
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
                let brief = redact_control_line(self.brain.as_ref(), &request.line);
                self.logger
                    .warn("control", &format!("控制请求已超时放弃，跳过执行：{brief}"));
                continue;
            }
            let reply = match control::parse(&request.line) {
                Ok(control) => control::handle(self, control),
                Err(message) => control::error(&message),
            };
            if request.reply.send(reply.to_string()).is_err() {
                let brief = redact_control_line(self.brain.as_ref(), &request.line);
                self.logger.warn(
                    "control",
                    &format!("控制请求办完了但没人收回复，命令行那边已经按超时回去：{brief}"),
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
            && !self.world.is_departing()
    }

    /// 执行一个效果。失败会向上传，由主循环决定是忍还是退。
    pub(super) fn execute(&mut self, effect: Effect) -> io::Result<()> {
        match effect {
            Effect::Log {
                level,
                target,
                message,
            } => self.logger.log(level, &target, &message),
            Effect::Quit { code } => {
                self.platform.close_chat_input();
                self.exit_code = Some(code);
            }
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
                    self.push_debug_log("behavior", behavior.label());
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
                    || self.world.is_onboarding()
                    || self.world.is_departing()
                {
                    return Ok(());
                }
                // 规则版的话已生效：先问 mod 改写（至少挂 5 秒），再交给大模型润色。
                let text = match self.mod_speech(&reason, &text) {
                    Some(rewritten) => {
                        self.world.say(
                            rewritten.clone(),
                            self.clock.mono(),
                            ms.max(MOD_REWRITE_MIN_MS),
                        );
                        rewritten
                    }
                    None => text,
                };
                let local = self.local_now();
                if let Some(brain) = self.brain.as_mut()
                    && !brain.ask(
                        &self.world,
                        local,
                        brain::Ask::React {
                            reason,
                            fallback: text,
                            ms,
                        },
                    )
                {
                    if brain.is_dead() {
                        self.logger.warn("llm", "大模型工作线程没了，这件事不问了");
                    } else {
                        self.logger
                            .info("llm", "上一件同类的事还没想完，这件不问了");
                    }
                }
            }
            Effect::ShowMenu => self.open_context_menu()?,
            Effect::ShowDebug => self.toggle_debug(),
            Effect::ShowSettings => {
                if let Some(ev) = self.open_settings() {
                    self.feed(vec![ev])?;
                }
            }
            Effect::ReplayOnboard => {
                let now = self.clock.mono();
                let name = self.persona.name.clone();
                self.platform.close_chat_input();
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
            Effect::PlaySound { cue, gain } => {
                self.platform
                    .play_sound(cue, gain, self.settings.volume, self.settings.muted);
            }
        }
        Ok(())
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
        let picked = self.surface.as_mut().and_then(|s| {
            s.popup_menu(TRAY_ITEMS)
                .map_err(|e| self.logger.warn("run", &format!("弹出托盘菜单失败：{e}")))
                .ok()
                .flatten()
        });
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
            Some(3) => Some(Event::RequestQuit {
                reason: "托盘菜单退出".into(),
                now: self.clock.mono(),
            }),
            _ => None,
        }
    }

    fn start_new_instance(&mut self) {
        let next_id = crate::instances::next_instance_id(&self.dirs, Some(&self.id));
        match crate::instances::spawn_instance(&next_id) {
            Ok(()) => self.logger.info("run", &format!("已拉起新实例 {next_id}")),
            Err(e) => self
                .logger
                .warn("run", &format!("拉起新实例 {next_id} 失败：{e}")),
        }
    }

    fn remove_instance_dir(dirs: &whisker_core::paths::AppDirs, id: &str) -> io::Result<()> {
        if !whisker_core::paths::is_safe_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "非法实例 ID"));
        }
        let dir = dirs.instance_dir(id);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let _ = std::fs::remove_file(dirs.shared_dir().join("peers").join(format!("{id}.json")));
        let any_left = std::fs::read_dir(dirs.home.join("instances"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.path().is_dir()
                    && e.file_name()
                        .to_str()
                        .is_some_and(whisker_core::paths::is_safe_id)
            });
        if !any_left {
            let _ = std::fs::remove_file(dirs.config_dir().join("onboard.json"));
        }
        Ok(())
    }

    /// 打开原生设置面板，保存后落盘并热重载。
    fn open_settings(&mut self) -> Option<Event> {
        let view = crate::settings::build_view(
            &self.dirs,
            self.platform.as_ref(),
            &self.settings,
            &self.id,
        );
        whisker_platform::settings::begin_session(self.persona.name.clone());
        let opened = std::time::Instant::now();
        let patch_res = self.platform.open_settings_dialog(&view);
        self.modal_time += opened.elapsed();
        let extras = whisker_platform::settings::take_session();
        let patch = patch_res
            .map_err(|e| {
                self.logger
                    .warn("settings", &format!("打开设置面板失败：{e}"))
            })
            .ok()?;
        let mut del_self = false;
        let mut del_peers = Vec::new();
        for id in extras.delete_instance_ids {
            if whisker_core::paths::is_safe_id(&id) {
                if id == self.id {
                    del_self = true;
                } else {
                    del_peers.push(id);
                }
            }
        }
        let mut quit_self = false;
        let mut stop_peers = Vec::new();
        for id in patch.iter().flat_map(|p| p.stop_instance_ids.iter()) {
            if id == &self.id {
                quit_self = true;
            } else {
                stop_peers.push(id.clone());
            }
        }
        if !stop_peers.is_empty() || !del_peers.is_empty() {
            let (platform, dirs) = (std::sync::Arc::clone(&self.platform), self.dirs.clone());
            let _ = std::thread::Builder::new()
                .name("voocat-peer-ops".into())
                .spawn(move || {
                    for id in stop_peers {
                        let _ = crate::instances::stop_instance(platform.as_ref(), &id);
                    }
                    for id in del_peers {
                        let _ = crate::instances::stop_instance(platform.as_ref(), &id);
                        for _ in 0..5 {
                            if Self::remove_instance_dir(&dirs, &id).is_ok() {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(120));
                        }
                    }
                });
        }
        if del_self {
            self.logger =
                whisker_core::logging::Logger::stderr(whisker_core::logging::LogLevel::Error);
            self.profile_path = std::path::PathBuf::new();
            let _ = Self::remove_instance_dir(&self.dirs, &self.id);
            return Some(Event::RequestQuit {
                reason: "设置面板删除当前实例".into(),
                now: self.clock.mono(),
            });
        }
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
        if let Some(msg) = outcome
            .data_dir_saved
            .then_some("数据目录已保存，重启后生效")
            .or_else(|| {
                patch
                    .data_dir
                    .is_some()
                    .then_some("数据目录保存失败，请查看日志")
            })
        {
            if outcome.data_dir_saved {
                self.logger.info("settings", msg);
            }
            if !self.quick_chat_blocked() {
                self.world.say(msg, self.clock.mono(), 5000);
            }
        }
        let mut renamed = false;
        if let Some(raw) = extras.new_cat_name.as_deref()
            && let Ok(name) = crate::onboard::check_name(raw, self.font.as_ref())
            && name != self.persona.name
        {
            if let Err(e) = crate::onboard::save_name(&self.dirs, &name) {
                self.logger.warn("settings", &format!("保存猫名失败：{e}"));
            } else {
                self.persona.name = name;
                self.sync_mod_context();
                renamed = true;
            }
        }
        if outcome.llm_changed || (renamed && self.brain.is_some()) {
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
        quit_self.then(|| Event::Quit {
            reason: "设置面板停止实例".into(),
        })
    }

    /// 主循环单轮卡顿超时后重装低级键鼠钩子（扣除模态弹窗阻塞耗时）。
    pub(super) fn rearm_after_stall(&mut self, turn: std::time::Duration) {
        let busy = turn.saturating_sub(self.modal_time);
        if busy < super::STALL_WARN {
            return;
        }
        self.logger.warn(
            "run",
            &format!("主循环这一轮卡了 {} 毫秒", busy.as_millis()),
        );
        if let Some(s) = self.surface.as_mut()
            && let Err(e) = s.rearm_sensors()
        {
            self.logger
                .warn("run", &format!("钩子重装失败，猫可能收不到键鼠：{e}"));
        }
    }
}
