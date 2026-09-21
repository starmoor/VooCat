//! 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。

use std::{io, sync::mpsc::Receiver};

use whisker_core::{
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    perceive::Lifecycle,
    pose::{CAT_TOP, HEAD_CENTER},
    world::MENU_ITEMS,
};
use whisker_platform::{
    info::{Monitor, SessionEvent},
    surface::UiEvent,
};

use super::{App, ControlRequest, control, render};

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
                UiEvent::Lifecycle(what) => events.push(Event::Lifecycle {
                    what: match what {
                        SessionEvent::Lock => Lifecycle::Lock,
                        SessionEvent::Unlock => Lifecycle::Unlock,
                        SessionEvent::RemoteConnect => Lifecycle::RemoteConnect,
                        SessionEvent::RemoteDisconnect => Lifecycle::RemoteDisconnect,
                        SessionEvent::Suspend => Lifecycle::Suspend,
                        SessionEvent::Resume => Lifecycle::Resume,
                    },
                    now: self.clock.unix(),
                }),
                UiEvent::DisplayChanged => self.relayout_requested = true,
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
            let reply = match control::parse(&request.line) {
                Ok(control) => control::handle(self, control),
                Err(message) => control::error(&message),
            };
            let _ = request.reply.send(reply.to_string());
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
                let pose = self.world.pose(now);
                self.frame = render(self, &pose)?;
                self.frames += 1;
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
            Effect::ShowMenu => {
                let picked = match self.surface.as_mut() {
                    Some(surface) => surface.popup_menu(MENU_ITEMS)?,
                    None => None,
                };
                if let Some(item) = picked {
                    for effect in self.world.handle(Event::Menu { item }) {
                        self.execute(effect)?;
                    }
                }
            }
        }
        Ok(())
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
            self.scale = dpi;
            self.logger.info("run", &format!("缩放变为 {:.2}", dpi));
        }
        self.relayout()
    }

    /// 把当前的窗口尺寸、可活动范围、头部位置告诉内核。
    pub(super) fn relayout(&mut self) -> io::Result<()> {
        let probe = render(self, &self.world.pose(self.clock.mono()))?;
        let size = Point::new(probe.width as i32, probe.height as i32);
        // 可活动范围是所有显示器工作区的并集，猫才能被拖到副屏去。
        let work = self
            .monitors
            .iter()
            .filter(|m| m.work.w > 0 && m.work.h > 0)
            .map(|m| m.work)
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
        let mut snapshot = saved.to_snapshot();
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
        let profile =
            crate::profile::Profile::from_snapshot(&self.world.snapshot(), self.clock.unix());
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
}
