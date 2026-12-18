//! 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。
//! 子模块导航：大模型回包 `brain_io`、调试面板 `debug`、弹窗与菜单 `dialogs`、效果执行 `effects`、显示器与档案 `layout`、开箱输入窗 `onboard`、提醒队列 `reminders`、设置与大模型热重载 `settings`。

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

use super::{App, ControlRequest, brain, control, render_rig, render_rig_scene};

mod brain_io;
mod debug;
mod dialogs;
mod effects;
mod layout;
pub(super) use debug::DebugTerrainCache;
mod onboard;
mod reminders;
pub(super) use reminders::PendingReminder;
mod settings;

pub(super) const BODY_TOOLS: &[&str] = &["stretch", "pounce", "drink", "eat"];
pub(super) const BUILTIN_TOOLS: &[&str] = &[
    "stretch",
    "pounce",
    "drink",
    "eat",
    "remember",
    "forget",
    "set_reminder",
    "list_reminders",
    "cancel_reminder",
];
pub(super) const MAX_TOOL_CALLS_PER_REPLY: usize = 16;
const REQUEST_BRIEF_CHARS: usize = 120;
/// 区分短按轻戳与拖拽的逻辑像素阈值。
const DRAG_THRESHOLD_PX: f32 = 6.0;
/// 判定连续狂点烦躁的滑动时间窗（毫秒）。
const POKE_WINDOW_MS: u64 = 1_800;
/// 时间窗内触发烦躁反馈所需的短按次数。
const POKE_ANNOYED_COUNT: usize = 3;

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
                    if self.focus_nameplate_if_active(&mut events)
                        || self.try_ack_bubble_click(x, y, &mut events)
                    {
                        continue;
                    }
                    self.drag_anchor = Some((x, y));
                    delta = None;
                    if self.world.is_onboarding() {
                        self.drag_active = true;
                        events.push(Event::DragStart {
                            pos: Point::new(x, y),
                        });
                    } else {
                        self.drag_active = false;
                    }
                }
                UiEvent::LeftDoubleClick { x, y } => {
                    self.poke_times.clear();
                    if self.focus_nameplate_if_active(&mut events)
                        || self.try_ack_bubble_click(x, y, &mut events)
                    {
                        continue;
                    }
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
                        self.drag_active = true;
                        delta = None;
                        events.push(Event::DragStart {
                            pos: Point::new(x, y),
                        });
                    }
                }
                UiEvent::Cursor { x, y } => delta = Some((x, y)),
                UiEvent::LeftUp { .. } => {
                    self.push_drag_delta(&mut events, delta);
                    delta = None;
                    if self.drag_active {
                        self.drag_anchor = None;
                        self.drag_active = false;
                        events.push(Event::DragEnd);
                    } else if self.drag_anchor.take().is_some() {
                        let now = self.clock.mono();
                        while self
                            .poke_times
                            .front()
                            .is_some_and(|&t| t > now || now.0.saturating_sub(t.0) > POKE_WINDOW_MS)
                        {
                            self.poke_times.pop_front();
                        }
                        self.poke_times.push_back(now);
                        let annoyed = self.poke_times.len() >= POKE_ANNOYED_COUNT;
                        events.push(Event::Poke { annoyed, now });
                    }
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

    pub(super) fn push_drag_delta(&mut self, events: &mut Vec<Event>, delta: Option<(i32, i32)>) {
        if let (Some(anchor), Some((x, y))) = (self.drag_anchor, delta) {
            let dx = x.saturating_sub(anchor.0);
            let dy = y.saturating_sub(anchor.1);
            if !self.drag_active {
                let threshold = (DRAG_THRESHOLD_PX * self.scale.max(0.5)).round() as i32;
                if dx.saturating_abs().max(dy.saturating_abs()) < threshold {
                    return;
                }
                self.drag_active = true;
                events.push(Event::DragStart {
                    pos: Point::new(anchor.0, anchor.1),
                });
            }
            events.push(Event::DragDelta { dx, dy });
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
