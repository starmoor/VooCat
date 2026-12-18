//! 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。
//! 请求形如 `{"cmd":"status"}`，回复一律带 `ok`，失败时带 `error`。
//! `sim-` 开头的命令是测试用的注入入口，往后的事件回放测试也从这里进。
//! 子模块导航：命令解析 `parse`、截屏与抓帧 `capture`、地形快照导出 `terrain`、番茄钟控制 `pomodoro`、测试注入与开箱模拟 `sim`。

use std::path::PathBuf;

use serde_json::{Value, json};
use whisker_core::{
    event::Event,
    geom::Point,
    perceive::{Lifecycle, WindowInfo},
    stats::Action,
    time::MonoMs,
};

use super::App;

mod capture;
mod parse;
mod pomodoro;
mod sim;
mod terrain;
#[cfg(test)]
mod tests;
#[cfg(test)]
use capture::clip;
pub(super) use capture::rect_json;
use capture::{frame, shot};
pub(super) use parse::parse;
use terrain::dump_terrain;
#[cfg(test)]
use whisker_core::geom::Rect;

/// 主人一句话的上限。它会整句进提示词与聊天历史，太长会把后面每一轮都撑大。
pub(crate) const MAX_CHAT_CHARS: usize = 500;
/// 管道线程等不到主循环时替它回的话。未被认领的请求会经原子 CAS 作废跳过，只有已被主循环
/// 认领的请求才会跑完（见 `helpers::answer`）。命令行靠这句话区分超时与未收到。
pub(crate) const LOOP_NO_ANSWER: &str = "主循环超时未回应";

#[derive(Debug)]
pub(super) enum Control {
    Status,
    Stop {
        reason: String,
    },
    Shot {
        path: Option<PathBuf>,
        padding: i32,
    },
    /// 把窗口合成后的样子存成 PNG。截不到桌面时的替代验证手段。
    Frame {
        path: Option<PathBuf>,
    },
    /// 导出脱敏桌面地形快照（兼容 `sim-windows --file`）。
    DumpTerrain,
    /// 测试用：把轮询到的光标位置替换成给定值，持续 `secs` 秒。
    SimCursor {
        pos: Point,
        secs: u64,
    },
    /// 测试用：从当前光标处模拟一次左键拖动；`hold_ms > 0` 时保持悬空并在到期后补发 `DragEnd`。
    SimDrag {
        dx: i32,
        dy: i32,
        hold_ms: u64,
    },
    /// 测试用：撤销光标覆盖。
    SimRelease,
    /// 主人跟猫说一句话，由大模型回答。
    Chat {
        text: String,
    },
    /// 重新读提醒表。命令行改完提醒后调它。
    ReloadReminders,
    /// 稍后提醒当前活跃提醒。
    SnoozeReminder {
        minutes: u64,
    },
    /// 重新读设置与大模型配置。命令行改完设置后调它。
    ReloadSettings,
    /// 测试用：让猫说一句话（支持三档气泡）。
    SimSay {
        text: String,
        ms: u64,
        kind: whisker_core::behavior::SpeechKind,
    },
    /// 测试用：对猫做一件事，喂食、喝水、玩耍、摸头。
    SimAction {
        action: Action,
    },
    /// 测试用：注入前台窗口，`secs` 秒内真实前台不会把它冲掉。
    SimFocus {
        exe: String,
        title: String,
        secs: u64,
    },
    /// 测试用：把空闲时长替换成给定值，持续 `secs` 秒。
    SimIdle {
        ms: u64,
        secs: u64,
    },
    /// 测试用：替换时区偏移，把本地时间挪到别的时间段，`secs` 秒内有效。
    SimClock {
        offset_secs: i32,
        secs: u64,
    },
    /// 测试用：注入锁屏、解锁、远程连接或断开、睡眠、唤醒、开机。
    /// `ago_ms` 把事件的发生时刻往回拨，用来伪造离开了很久。
    SimSession {
        what: Lifecycle,
        ago_ms: u64,
    },
    /// 运行中的实例装了哪些 mod，没装上的附原因。
    ModList,
    /// 重新读 mods 目录。命令行改完 mod 后调它。
    ModReload,
    /// 测试用：调一个工具，走的是大模型调用工具的同一条路。猫自带的与 mod 登记的都能调。
    SimTool {
        name: String,
        args: Value,
    },
    /// 测试用：注入密码框焦点信号。
    SimPassword {
        on: bool,
    },
    /// 测试用：注入可见窗口列表（Z 序从前到后）；`None` 表示清除注入。
    SimWindows {
        windows: Option<Vec<WindowInfo>>,
    },
    /// 测试用：无视稳定门控发起 1 至 4 跳连续跳跃（`Some(0)` 跳向地面，`None` 自动挑选）。
    SimJump {
        target: Option<u64>,
    },
    /// 同伴猫通过控制管道发来的位置通知（也可用于本地测试与联调）。
    PeerPing {
        id: String,
        pos: Point,
        head: Point,
        facing_left: bool,
        secs: u64,
    },
    /// 测试用：启动或跳转到指定开箱幕次。
    SimOnboard {
        act: whisker_core::onboard::OnboardAct,
        replay: Option<bool>,
    },
    /// 测试用：向第三幕鱼形铭牌注入聚焦、打字、确认或跳过。
    SimText {
        text: Option<String>,
        confirm: bool,
        skip: bool,
        focus: bool,
    },
    /// 测试用：向第四幕呼叫喵星注入提交、先留着或跳过。
    SimCall {
        planet: Option<String>,
        key: String,
        base_url: String,
        model: String,
        keep: bool,
        skip: bool,
    },
    /// 测试用：强制触发单个微动作（绕过冷却与概率）。
    SimMicro {
        id: whisker_core::behavior::MicroId,
        variant: Option<u8>,
    },
    /// 番茄钟陪伴模式控制与查询。
    Pomodoro(pomodoro::PomodoroAction),
}

pub(super) fn error(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

fn override_until(app: &App, secs: u64) -> MonoMs {
    MonoMs(app.clock.mono().0.saturating_add(secs.saturating_mul(1000)))
}

/// 喂入单个事件并执行全部效果，不因中途失败而短路，返回最后一条错误信息。
fn feed_all(app: &mut App, event: Event) -> Result<(), String> {
    let mut failed = None;
    for effect in app.world.handle(event) {
        if let Err(e) = app.execute(effect) {
            failed = Some(e.to_string());
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

pub(super) fn handle(app: &mut App, control: Control) -> Value {
    match control {
        Control::Status => pomodoro::status_with_pomodoro(app),
        Control::Stop { reason } => stop(app, &reason),
        Control::Shot { path, padding } => shot(app, path, padding),
        Control::Frame { path } => frame(app, path),
        Control::DumpTerrain => dump_terrain(app),
        Control::SimCursor { pos, secs } => {
            let until_ms = secs.saturating_mul(1000);
            app.cursor_override = Some((pos, override_until(app, secs)));
            json!({"ok": true, "until_ms": until_ms})
        }
        Control::SimDrag { dx, dy, hold_ms } => sim::sim_drag(app, dx, dy, hold_ms),
        Control::SimRelease => {
            app.cursor_override = None;
            if app.pending_drag_release.take().is_some()
                && let Err(e) = feed_all(app, Event::DragEnd)
            {
                return error(&format!("松开模拟拖动出错：{e}"));
            }
            json!({"ok": true})
        }
        Control::SimClock { offset_secs, secs } => {
            app.clock_override = Some((offset_secs, override_until(app, secs)));
            json!({"ok": true})
        }
        Control::Chat { text } => {
            if text.is_empty() {
                return error("话是空的");
            }
            let local = app.local_now();
            let Some(brain) = app.brain.as_mut() else {
                return error(
                    "没配大模型，猫只会按模板说话。写 config/llm.toml，或设 DEEPSEEK_API_KEY、ZHIPU_API_KEY",
                );
            };
            let queued = brain.ask(&app.world, local, super::brain::Ask::Chat { text });
            if queued {
                json!({"ok": true, "queued": true})
            } else {
                error("上一句还没想完，稍后再问")
            }
        }
        Control::ReloadReminders => match app.reload_reminders() {
            Ok(()) => json!({"ok": true}),
            Err(e) => error(&format!("提醒表读不出来：{e}")),
        },
        Control::SnoozeReminder { minutes } => {
            let snoozed = app.snooze_active_reminder(minutes.saturating_mul(60_000));
            json!({"ok": true, "snoozed": snoozed, "minutes": minutes})
        }
        Control::ReloadSettings => match app.reload_settings() {
            Ok(()) => {
                app.reload_llm();
                json!({
                    "ok": true,
                    "volume": app.settings.volume,
                    "muted": app.settings.muted,
                    "wander": app.settings.wander.as_str(),
                    "window_terrain": app.settings.window_terrain,
                    "do_not_disturb": app.settings.do_not_disturb,
                    "gaze_mode": app.settings.gaze_mode.as_str(),
                })
            }
            Err(e) => error(&format!("设置读不出来：{e}")),
        },
        Control::SimSay { text, ms, kind } => {
            app.world.say_with_kind(text, kind, app.clock.mono(), ms);
            json!({"ok": true})
        }
        Control::SimAction { action } => match feed_all(app, Event::Action(action)) {
            Err(e) => error(&format!("动作出错：{e}")),
            Ok(()) => json!({"ok": true, "needs": super::status::needs_json(app)}),
        },
        Control::SimFocus { exe, title, secs } => {
            app.focus_override = Some((exe.clone(), title.clone(), override_until(app, secs)));
            let info = whisker_core::apps::classify(&exe, &title);
            let now = app.clock.unix();
            match feed_all(
                app,
                Event::Focus {
                    exe: info.name,
                    title,
                    category: info.category,
                    pid: 0,
                    rect: None,
                    now,
                },
            ) {
                Err(e) => error(&format!("注入焦点出错：{e}")),
                Ok(()) => json!({"ok": true}),
            }
        }
        Control::SimIdle { ms, secs } => {
            app.idle_override = Some((ms, override_until(app, secs)));
            json!({"ok": true})
        }
        Control::ModList => app.mods.summary(),
        Control::ModReload => {
            let reports = app.mods.reload();
            app.note_mod_reports(&reports);
            app.sync_mod_context();
            app.apply_mod_look();
            let reports: Vec<Value> = reports
                .iter()
                .map(|report| json!({"id": report.id, "ok": report.ok, "message": report.message}))
                .collect();
            json!({"ok": true, "reports": reports})
        }
        Control::SimTool { name, args } => {
            if !app.tool_exists(&name) {
                return error(&format!("不认识工具 {name}"));
            }
            // 与大模型调用同一条路，日志也记在同一处：猫说了这句、做了这个动作，事后要查得到是谁调的。
            let (reply, note) = match app.mod_tool(&name, args.clone()) {
                Some(Ok(count)) => (
                    json!({"ok": true, "intents": count}),
                    format!("交出 {count} 件事"),
                ),
                Some(Err(e)) => (error(&format!("工具出错：{e}")), format!("没做成：{e}")),
                None => {
                    let note = app.run_tool(&name, Some(args.clone()));
                    (json!({"ok": true, "note": note.clone()}), note)
                }
            };
            app.logger
                .info("tool", &format!("sim-tool {name} {args} {note}"));
            reply
        }
        Control::SimPassword { on } => {
            app.password_override = if on { Some(true) } else { None };
            app.last_password_focus = on;
            if !on {
                app.focus_dirty = true;
            }
            let now = app.clock.mono();
            match feed_all(app, Event::PasswordFocus { focused: on, now }) {
                Err(e) => error(&format!("注入密码框焦点出错：{e}")),
                Ok(()) => json!({
                    "ok": true,
                    "password_focus": on,
                    "cover_phase": app.world.cover_phase().label(),
                }),
            }
        }
        Control::SimWindows { windows } => sim::sim_windows(app, windows),
        Control::SimJump { target } => sim::sim_jump(app, target),
        Control::PeerPing {
            id,
            pos,
            head,
            facing_left,
            secs,
        } => sim::peer_ping(app, id, pos, head, facing_left, secs),
        Control::SimSession { what, ago_ms } => match feed_all(
            app,
            Event::Lifecycle {
                what,
                now: whisker_core::time::UnixMs(app.clock.unix().0.saturating_sub(ago_ms)),
            },
        ) {
            Err(e) => error(&format!("注入会话事件出错：{e}")),
            Ok(()) => json!({"ok": true}),
        },
        Control::SimOnboard { act, replay } => sim::sim_onboard(app, act, replay),
        Control::SimText {
            text,
            confirm,
            skip,
            focus,
        } => sim::sim_text(app, text, confirm, skip, focus),
        Control::SimCall {
            planet,
            key,
            base_url,
            model,
            keep,
            skip,
        } => sim::sim_call(app, planet, key, base_url, model, keep, skip),
        Control::SimMicro { id, variant } => match app.world.force_micro(id, variant) {
            Ok(()) => json!({"ok": true, "micro": id.as_str()}),
            Err(msg) => error(msg),
        },
        Control::Pomodoro(action) => pomodoro::handle(app, action),
    }
}

fn stop(app: &mut App, reason: &str) -> Value {
    match feed_all(
        app,
        Event::Quit {
            reason: reason.to_string(),
        },
    ) {
        Err(e) => error(&format!("退出途中出错：{e}")),
        Ok(()) => json!({"ok": true, "stopping": true}),
    }
}
