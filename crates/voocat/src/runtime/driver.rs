//! 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。
//! 子模块导航：伴随环境音循环驱动 `ambient_audio`、大模型回包 `brain_io`、控制通道与卡顿恢复 `control_io`、调试面板 `debug`、弹窗与菜单 `dialogs`、效果执行 `effects`、显示器与档案 `layout`、多情绪拟猫声谱控制器 `mood_vocal`、开箱输入窗 `onboard`、迷你计时浮窗 `pomodoro_window`、提醒队列 `reminders`、设置与大模型热重载 `settings`、微天气后台同步 `weather_sync`、定时收尾仪式 `wind_down`。

use std::io;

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

use super::{App, brain, control, render_rig, render_rig_scene_with_options};

mod ambient_audio;
#[cfg(test)]
pub(in crate::runtime) use ambient_audio::AmbientAudioController;
mod brain_io;
mod control_io;
mod debug;
mod dialogs;
mod effects;
mod layout;
pub(in crate::runtime) mod mood_vocal;
pub(super) use debug::{BioDebugPanelView, BioDebugRuntime, DebugTerrainCache};
mod onboard;
pub(in crate::runtime) mod pomodoro_window;
mod reminders;
pub(super) use reminders::PendingReminder;
mod settings;
mod weather_sync;
pub(in crate::runtime) mod wind_down;

pub(super) const BODY_TOOLS: &[&str] = &[
    "stretch",
    "pounce",
    "drink",
    "eat",
    "knead",
    "groom",
    "yawn",
    "nap",
    "react_mood",
];
pub(super) const BUILTIN_TOOLS: &[&str] = &[
    "stretch",
    "pounce",
    "drink",
    "eat",
    "knead",
    "groom",
    "yawn",
    "nap",
    "react_mood",
    "remember",
    "forget",
    "set_reminder",
    "list_reminders",
    "cancel_reminder",
];
pub(super) const MAX_TOOL_CALLS_PER_REPLY: usize = 16;
/// 区分短按轻戳与拖拽的逻辑像素阈值。
const DRAG_THRESHOLD_PX: f32 = 6.0;
/// 判定连续狂点烦躁的滑动时间窗（毫秒）。
const POKE_WINDOW_MS: u64 = 1_800;
/// 时间窗内触发烦躁反馈所需的短按次数。
const POKE_ANNOYED_COUNT: usize = 3;

impl App {
    /// 把窗口事件翻成内核事件。拖动中窗口跟上之前会攒下好几条光标消息，只取最后一条。
    pub(super) fn collect_ui(&mut self) -> Vec<Event> {
        self.poll_weather_sync();
        self.sync_ambient_audio();
        let _ = self.poll_pomodoro_mini_window(self.clock.mono());
        let mut events = self.poll_modeless_dialogs();
        self.drain_standalone_bubble_clicks(&mut events);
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
                UiEvent::Close => {
                    self.stop_ambient_audio();
                    self.close_pomodoro_mini_window();
                    events.push(Event::RequestQuit {
                        reason: "窗口被关闭".into(),
                        now: self.clock.mono(),
                    });
                }
                UiEvent::Shutdown => {
                    self.stop_ambient_audio();
                    self.close_pomodoro_mini_window();
                    events.push(Event::Quit {
                        reason: "系统关机或注销".into(),
                    });
                }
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
                UiEvent::TrayHover => self.show_tray_status_card(),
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

    /// 此刻是否允许为 `Flavor` 插曲台词调用 mod 并弹出气泡。
    fn can_show_flavor(&self, now: whisker_core::time::MonoMs) -> bool {
        self.world.speech(now).is_none()
            && self.world.behavior() != Behavior::Sleep
            && self.world.cover_phase() == CoverPhase::Off
            && !self.world.perception().password_focus
            && !self.world.is_onboarding()
            && !self.world.is_departing()
    }
}
