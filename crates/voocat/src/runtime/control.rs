//! 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。
//! 请求形如 `{"cmd":"status"}`，回复一律带 `ok`，失败时带 `error`。
//! `sim-` 开头的命令是测试用的注入入口，往后的事件回放测试也从这里进。

use std::{io, path::PathBuf};

use serde_json::{Value, json};
use whisker_core::{
    event::Event,
    geom::{Point, Rect},
    paths::display_path,
    perceive::Lifecycle,
    stats::Action,
    time::MonoMs,
};

use super::App;

/// 主人一句话的上限。它会整句进提示词与聊天历史，太长会把后面每一轮都撑大。
pub(crate) const MAX_CHAT_CHARS: usize = 500;
/// 管道线程等不到主循环时替它回的话。主循环只是忙着，请求照样会办。命令行那头靠这句话把“实例忙”
/// 与“实例没收到”分开报，见 `commands::pack::notify_running`。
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
    /// 测试用：把轮询到的光标位置替换成给定值，持续 `secs` 秒。
    SimCursor {
        pos: Point,
        secs: u64,
    },
    /// 测试用：从当前光标处模拟一次左键拖动。
    SimDrag {
        dx: i32,
        dy: i32,
    },
    /// 测试用：撤销光标覆盖。
    SimRelease,
    /// 主人跟猫说一句话，由大模型回答。
    Chat {
        text: String,
    },
    /// 重新读提醒表。命令行改完提醒后调它。
    ReloadReminders,
    /// 重新读设置与大模型配置。命令行改完设置后调它。
    ReloadSettings,
    /// 测试用：让猫说一句话。
    SimSay {
        text: String,
        ms: u64,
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
}

pub(super) fn error(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

/// 取一个 32 位整数分量。缺了或超出范围的值都报错，不悄悄截断成别的坐标。
fn coordinate(value: &Value, cmd: &str, field: &str) -> Result<i32, String> {
    let raw = value
        .get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("{cmd} 需要 {field}"))?;
    i32::try_from(raw).map_err(|_| format!("{cmd} 的 {field} 超出范围：{raw}"))
}

pub(super) fn parse(line: &str) -> Result<Control, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("请求不是 JSON：{e}"))?;
    let cmd = value
        .get("cmd")
        .and_then(Value::as_str)
        .ok_or("请求里没有 cmd")?;
    match cmd {
        "status" => Ok(Control::Status),
        "stop" => Ok(Control::Stop {
            reason: value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("stop 命令")
                .to_string(),
        }),
        "frame" => Ok(Control::Frame {
            path: value.get("path").and_then(Value::as_str).map(PathBuf::from),
        }),
        "shot" => Ok(Control::Shot {
            path: value.get("path").and_then(Value::as_str).map(PathBuf::from),
            padding: value
                .get("padding")
                .and_then(Value::as_i64)
                .unwrap_or(120)
                .clamp(0, 2000) as i32,
        }),
        "sim-cursor" => Ok(Control::SimCursor {
            pos: Point::new(coordinate(&value, cmd, "x")?, coordinate(&value, cmd, "y")?),
            secs: value
                .get("secs")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .min(600),
        }),
        "sim-drag" => {
            // 不给就当 0。
            let step = |field: &str| match value.get(field).and_then(Value::as_i64) {
                None => Ok(0),
                Some(raw) => {
                    i32::try_from(raw).map_err(|_| format!("sim-drag 的 {field} 超出范围：{raw}"))
                }
            };
            Ok(Control::SimDrag {
                dx: step("dx")?,
                dy: step("dy")?,
            })
        }
        "sim-release" => Ok(Control::SimRelease),
        "reload-reminders" => Ok(Control::ReloadReminders),
        "reload-settings" => Ok(Control::ReloadSettings),
        "chat" => {
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .ok_or("chat 需要 text")?
                .trim()
                .to_string();
            // 这段话会整句进提示词与聊天历史。不设上限，一条超长输入能把后面每一轮都撑大。
            if text.chars().count() > MAX_CHAT_CHARS {
                return Err(format!("话太长了，最多 {MAX_CHAT_CHARS} 个字"));
            }
            Ok(Control::Chat { text })
        }
        "sim-say" => {
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .ok_or("sim-say 需要 text")?;
            Ok(Control::SimSay {
                text: text.to_string(),
                ms: value
                    .get("ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(4000)
                    .min(600_000),
            })
        }
        "sim-action" => {
            let action = match value.get("what").and_then(Value::as_str) {
                Some("eat") => Action::Eat,
                Some("drink") => Action::Drink,
                Some("play") => Action::Play,
                Some("snack") => Action::Snack,
                Some("pet") => Action::Pet,
                other => return Err(format!("sim-action 的 what 不认识：{other:?}")),
            };
            Ok(Control::SimAction { action })
        }
        "sim-focus" => {
            let exe = value
                .get("exe")
                .and_then(Value::as_str)
                .ok_or("sim-focus 需要 exe")?;
            Ok(Control::SimFocus {
                exe: exe.to_string(),
                title: value
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                secs: value
                    .get("secs")
                    .and_then(Value::as_u64)
                    .unwrap_or(600)
                    .min(3600),
            })
        }
        "sim-idle" => Ok(Control::SimIdle {
            ms: value
                .get("ms")
                .and_then(Value::as_u64)
                .ok_or("sim-idle 需要 ms")?,
            secs: value
                .get("secs")
                .and_then(Value::as_u64)
                .unwrap_or(30)
                .min(3600),
        }),
        "sim-clock" => {
            // 与坐标一致：超出 i32 的值报错，不悄悄截断成另一个偏移。
            let raw = value
                .get("offset_secs")
                .and_then(Value::as_i64)
                .ok_or("sim-clock 需要 offset_secs")?;
            let offset_secs = i32::try_from(raw)
                .map_err(|_| format!("sim-clock 的 offset_secs 超出范围：{raw}"))?;
            Ok(Control::SimClock {
                offset_secs,
                secs: value
                    .get("secs")
                    .and_then(Value::as_u64)
                    .unwrap_or(600)
                    .min(3600),
            })
        }
        "sim-session" => {
            let what = match value.get("what").and_then(Value::as_str) {
                Some("lock") => Lifecycle::Lock,
                Some("unlock") => Lifecycle::Unlock,
                Some("connect") => Lifecycle::RemoteConnect,
                Some("disconnect") => Lifecycle::RemoteDisconnect,
                Some("suspend") => Lifecycle::Suspend,
                Some("resume") => Lifecycle::Resume,
                Some("boot") => Lifecycle::Boot,
                other => return Err(format!("sim-session 的 what 不认识：{other:?}")),
            };
            Ok(Control::SimSession {
                what,
                ago_ms: value
                    .get("ago_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(7 * 86_400_000),
            })
        }
        "mod-list" => Ok(Control::ModList),
        "mod-reload" => Ok(Control::ModReload),
        "sim-tool" => {
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .ok_or("sim-tool 需要 name")?
                .to_string();
            // 不给参数当空表。给了就得是对象：工具的参数都是具名字段。
            let args = value.get("args").cloned().unwrap_or(Value::Null);
            if !args.is_null() && !args.is_object() {
                return Err("sim-tool 的 args 要是一个 JSON 对象".into());
            }
            Ok(Control::SimTool { name, args })
        }
        "sim-password" => {
            let on = value
                .get("on")
                .and_then(Value::as_bool)
                .ok_or("sim-password 需要布尔值 on")?;
            Ok(Control::SimPassword { on })
        }
        "peer-ping" => {
            let id = value
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| whisker_core::paths::is_safe_id(id))
                .ok_or("peer-ping 需要合法的 id")?
                .to_string();
            let pos = Point::new(coordinate(&value, cmd, "x")?, coordinate(&value, cmd, "y")?);
            let head = match (value.get("head_x"), value.get("head_y")) {
                (Some(_), Some(_)) => Point::new(
                    coordinate(&value, cmd, "head_x")?,
                    coordinate(&value, cmd, "head_y")?,
                ),
                _ => Point::new(pos.x + 129, pos.y + 165),
            };
            let facing_left = value
                .get("facing_left")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let secs = value
                .get("secs")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .clamp(1, 60);
            Ok(Control::PeerPing {
                id,
                pos,
                head,
                facing_left,
                secs,
            })
        }
        "sim-onboard" => {
            let act = match value.get("act").and_then(Value::as_str) {
                None => whisker_core::onboard::OnboardAct::Package,
                Some(raw) => whisker_core::onboard::OnboardAct::parse(raw)
                    .ok_or_else(|| format!("sim-onboard 的 act 不认识：{raw}"))?,
            };
            let replay = value.get("replay").and_then(Value::as_bool);
            Ok(Control::SimOnboard { act, replay })
        }
        "sim-text" => {
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string);
            let confirm = value
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let skip = value.get("skip").and_then(Value::as_bool).unwrap_or(false);
            let focus = value.get("focus").and_then(Value::as_bool).unwrap_or(false);
            if text.is_none() && !skip && !focus {
                return Err("sim-text 需要 text、focus 或 skip".into());
            }
            Ok(Control::SimText {
                text,
                confirm,
                skip,
                focus,
            })
        }
        "sim-call" => {
            let keep = value.get("keep").and_then(Value::as_bool).unwrap_or(false);
            let skip = value.get("skip").and_then(Value::as_bool).unwrap_or(false);
            let planet = value
                .get("planet")
                .and_then(Value::as_str)
                .map(str::to_string);
            let key = value
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let base_url = value
                .get("base_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let model = value
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            Ok(Control::SimCall {
                planet,
                key,
                base_url,
                model,
                keep,
                skip,
            })
        }
        other => Err(format!("未知命令 {other:?}")),
    }
}

pub(super) fn handle(app: &mut App, control: Control) -> Value {
    match control {
        Control::Status => super::status::status(app),
        Control::Stop { reason } => stop(app, &reason),
        Control::Shot { path, padding } => shot(app, path, padding),
        Control::Frame { path } => frame(app, path),
        Control::SimCursor { pos, secs } => {
            app.cursor_override = Some((pos, MonoMs(app.clock.mono().0 + secs * 1000)));
            json!({"ok": true, "until_ms": secs * 1000})
        }
        Control::SimDrag { dx, dy } => {
            let start = app
                .polled_cursor()
                .ok()
                .flatten()
                .unwrap_or_else(|| app.world.head_center());
            let mut feed = |event: Event| -> io::Result<()> {
                for effect in app.world.handle(event) {
                    app.execute(effect)?;
                }
                Ok(())
            };
            let outcome = feed(Event::DragStart { pos: start })
                .and_then(|()| {
                    // 分十步走，模拟真实的拖动过程。每步是前后两个累计量的差，十步加起来正好是
                    // 要求的位移，负数也成立。中间量用 i64 算，乘十不会溢出。
                    let (dx, dy) = (i64::from(dx), i64::from(dy));
                    for i in 1..=10 {
                        feed(Event::DragDelta {
                            dx: (dx * i / 10 - dx * (i - 1) / 10) as i32,
                            dy: (dy * i / 10 - dy * (i - 1) / 10) as i32,
                        })?;
                    }
                    Ok(())
                })
                .and_then(|()| feed(Event::DragEnd));
            match outcome {
                Ok(()) => json!({"ok": true, "x": app.world.pos.x, "y": app.world.pos.y}),
                Err(e) => error(&format!("模拟拖动出错：{e}")),
            }
        }
        Control::SimRelease => {
            app.cursor_override = None;
            json!({"ok": true})
        }
        Control::SimClock { offset_secs, secs } => {
            app.clock_override = Some((offset_secs, MonoMs(app.clock.mono().0 + secs * 1000)));
            json!({"ok": true})
        }
        Control::Chat { text } => {
            if text.is_empty() {
                return error("话是空的");
            }
            let local = app.local_now();
            let Some(brain) = app.brain.as_mut() else {
                return error(
                    "没配大模型，猫只会按模板说话。写 config/llm.toml，或设 ZHIPU_API_KEY、DEEPSEEK_API_KEY",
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
        Control::ReloadSettings => match app.reload_settings() {
            Ok(()) => {
                app.reload_llm();
                json!({
                    "ok": true,
                    "volume": app.settings.volume,
                    "muted": app.settings.muted,
                })
            }
            Err(e) => error(&format!("设置读不出来：{e}")),
        },
        Control::SimSay { text, ms } => {
            app.world.say(text, app.clock.mono(), ms);
            json!({"ok": true})
        }
        Control::SimAction { action } => {
            let effects = app.world.handle(Event::Action(action));
            let mut failed = None;
            for effect in effects {
                if let Err(e) = app.execute(effect) {
                    failed = Some(e.to_string());
                }
            }
            match failed {
                Some(e) => error(&format!("动作出错：{e}")),
                None => json!({"ok": true, "needs": super::status::needs_json(app)}),
            }
        }
        Control::SimFocus { exe, title, secs } => {
            app.focus_override = Some((
                exe.clone(),
                title.clone(),
                MonoMs(app.clock.mono().0 + secs * 1000),
            ));
            let info = whisker_core::apps::classify(&exe, &title);
            let now = app.clock.unix();
            let mut failed = None;
            for effect in app.world.handle(Event::Focus {
                exe: info.name,
                title,
                category: info.category,
                pid: 0,
                rect: None,
                now,
            }) {
                if let Err(e) = app.execute(effect) {
                    failed = Some(e.to_string());
                }
            }
            match failed {
                Some(e) => error(&format!("注入焦点出错：{e}")),
                None => json!({"ok": true}),
            }
        }
        Control::SimIdle { ms, secs } => {
            app.idle_override = Some((ms, MonoMs(app.clock.mono().0 + secs * 1000)));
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
            let mut failed = None;
            for effect in app.world.handle(Event::PasswordFocus { focused: on, now }) {
                if let Err(e) = app.execute(effect) {
                    failed = Some(e.to_string());
                }
            }
            match failed {
                Some(e) => error(&format!("注入密码框焦点出错：{e}")),
                None => json!({
                    "ok": true,
                    "password_focus": on,
                    "cover_phase": app.world.cover_phase().label(),
                }),
            }
        }
        Control::PeerPing {
            id,
            pos,
            head,
            facing_left,
            secs,
        } => {
            let now = app.clock.mono();
            let until = MonoMs(now.0.saturating_add(secs * 1000));
            if id != app.id {
                app.peer_pings.retain(|(p, _)| p.id != id);
                app.peer_pings.push((
                    whisker_core::event::PeerCat {
                        id,
                        pos,
                        head,
                        facing_left,
                    },
                    until,
                ));
            }
            let peers = app.merged_peers(now);
            let count = peers.len();
            let _ = app.feed(vec![Event::Peers(peers)]);
            json!({"ok": true, "peers": count})
        }
        Control::SimSession { what, ago_ms } => {
            let mut failed = None;
            for effect in app.world.handle(Event::Lifecycle {
                what,
                now: whisker_core::time::UnixMs(app.clock.unix().0.saturating_sub(ago_ms)),
            }) {
                if let Err(e) = app.execute(effect) {
                    failed = Some(e.to_string());
                }
            }
            match failed {
                Some(e) => error(&format!("注入会话事件出错：{e}")),
                None => json!({"ok": true}),
            }
        }
        Control::SimOnboard { act, replay } => {
            let now = app.clock.mono();
            let ev = if replay.is_some() || !app.world.is_onboarding() {
                app.pending_onboard_call = None;
                Event::OnboardStart {
                    act,
                    replay: replay.unwrap_or(false),
                    name: app.persona.name.clone(),
                    now,
                }
            } else {
                Event::OnboardInput {
                    input: whisker_core::onboard::OnboardInput::JumpAct(act),
                }
            };
            if let Err(e) = app.feed(vec![ev]) {
                return error(&format!("切换开箱幕次出错：{e}"));
            }
            app.sync_onboard_ui();
            json!({
                "ok": true,
                "onboard": app.world.onboard_act().map(whisker_core::onboard::OnboardAct::as_str),
                "speech": app.world.speech(app.clock.mono()),
            })
        }
        Control::SimText {
            text,
            confirm,
            skip,
            focus,
        } => {
            let res = if skip {
                app.feed(vec![Event::OnboardInput {
                    input: whisker_core::onboard::OnboardInput::SkipName,
                }])
            } else if let Some(text) = text {
                app.submit_onboard_name(&text, confirm)
            } else if focus {
                app.feed(vec![Event::OnboardInput {
                    input: whisker_core::onboard::OnboardInput::FocusNameplate,
                }])
            } else {
                Ok(())
            };
            if let Err(e) = res {
                return error(&format!("注入铭牌输入出错：{e}"));
            }
            app.sync_onboard_ui();
            json!({
                "ok": true,
                "onboard": app.world.onboard_act().map(whisker_core::onboard::OnboardAct::as_str),
                "speech": app.world.speech(app.clock.mono()),
            })
        }
        Control::SimCall {
            planet,
            key,
            base_url,
            model,
            keep,
            skip,
        } => {
            let res = if skip {
                app.pending_onboard_call = None;
                app.feed(vec![Event::OnboardInput {
                    input: whisker_core::onboard::OnboardInput::CallSkip,
                }])
            } else if keep {
                app.feed(vec![Event::OnboardInput {
                    input: whisker_core::onboard::OnboardInput::CallKeep,
                }])
            } else {
                let raw_planet = planet.as_deref().unwrap_or("glm");
                let Some(parsed) = crate::onboard::Planet::parse(raw_planet) else {
                    return error(&format!("sim-call 的 planet 不认识：{raw_planet}"));
                };
                app.submit_onboard_call(crate::onboard::Call {
                    planet: parsed,
                    key,
                    base_url,
                    model,
                })
            };
            if let Err(e) = res {
                return error(&format!("注入呼叫喵星出错：{e}"));
            }
            app.sync_onboard_ui();
            json!({
                "ok": true,
                "onboard": app.world.onboard_act().map(whisker_core::onboard::OnboardAct::as_str),
                "speech": app.world.speech(app.clock.mono()),
            })
        }
    }
}

fn stop(app: &mut App, reason: &str) -> Value {
    let effects = app.world.handle(Event::Quit {
        reason: reason.to_string(),
    });
    let mut failed = None;
    for effect in effects {
        if let Err(e) = app.execute(effect) {
            failed = Some(e.to_string());
        }
    }
    match failed {
        Some(e) => error(&format!("退出途中出错：{e}")),
        None => json!({"ok": true, "stopping": true}),
    }
}

/// 截窗口周围一圈屏幕。范围裁在所在显示器里。
fn shot(app: &mut App, path: Option<PathBuf>, padding: i32) -> Value {
    let monitor = match app.monitors.get(app.monitor) {
        Some(m) => m.bounds,
        None => return error("不知道窗口在哪块显示器上"),
    };
    let want = app.world.rect().inflated(padding);
    let clipped = clip(want, monitor);
    let Some(region) = clipped else {
        return error("截取区域为空");
    };
    let frame = match app.platform.capture_region(region) {
        Ok(frame) => frame,
        Err(e) => return error(&format!("截屏失败：{e}")),
    };
    let path = path.unwrap_or_else(|| {
        app.dirs
            .home
            .join("shots")
            .join(format!("{}-{}.png", app.id, app.clock.unix().0))
    });
    if let Err(e) = crate::pngutil::write_png(&frame, &path) {
        return error(&format!("截图写盘失败：{e}"));
    }
    app.logger
        .info("control", &format!("截图存到 {}", display_path(&path)));
    json!({
        "ok": true,
        "path": display_path(&path),
        "width": frame.width,
        "height": frame.height,
        "region": rect_json(region),
    })
}

/// 让窗口交出自己合成后的内容并存盘。
fn frame(app: &mut App, path: Option<PathBuf>) -> Value {
    let Some(surface) = app.surface.as_ref() else {
        return error("headless 实例没有窗口");
    };
    let captured = match surface.snapshot() {
        Ok(captured) => captured,
        Err(e) => return error(&format!("抓取窗口内容失败：{e}")),
    };
    let path = path.unwrap_or_else(|| {
        app.dirs
            .home
            .join("shots")
            .join(format!("{}-frame-{}.png", app.id, app.clock.unix().0))
    });
    if let Err(e) = crate::pngutil::write_png(&captured, &path) {
        return error(&format!("写盘失败：{e}"));
    }
    json!({
        "ok": true,
        "path": display_path(&path),
        "width": captured.width,
        "height": captured.height,
    })
}

/// 两个矩形的交集，不相交时返回 None。
fn clip(a: Rect, b: Rect) -> Option<Rect> {
    let l = a.x.max(b.x);
    let t = a.y.max(b.y);
    let r = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    (r > l && bottom > t).then(|| Rect::new(l, t, r - l, bottom - t))
}

pub(super) fn rect_json(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests::{app, monitors};
    use whisker_core::perceive::Presence;
    use whisker_core::time::UnixMs;

    #[test]
    fn malformed_requests_carry_a_reason() {
        assert!(parse("not json").unwrap_err().contains("JSON"));
        assert!(parse("42").unwrap_err().contains("cmd"));
        assert!(parse(r#"{"cmd":"nope"}"#).unwrap_err().contains("未知命令"));
        assert!(
            parse(r#"{"cmd":"sim-cursor","x":1}"#)
                .unwrap_err()
                .contains("需要 y")
        );
        assert!(
            parse(r#"{"cmd":"sim-cursor","x":4294967296,"y":0}"#)
                .unwrap_err()
                .contains("超出范围")
        );
        assert!(
            parse(r#"{"cmd":"sim-drag","dx":3000000000}"#)
                .unwrap_err()
                .contains("超出范围")
        );
        assert!(matches!(
            parse(r#"{"cmd":"shot","padding":-9}"#),
            Ok(Control::Shot { padding: 0, .. })
        ));
        // 时区偏移超出 i32 报错，不截断。
        assert!(
            parse(r#"{"cmd":"sim-clock","offset_secs":4294967296}"#)
                .unwrap_err()
                .contains("超出范围")
        );
        assert!(matches!(
            parse(r#"{"cmd":"sim-clock","offset_secs":-3600}"#),
            Ok(Control::SimClock {
                offset_secs: -3600,
                secs: 600
            })
        ));
        // sim-tool 不给参数当空表，给了就得是对象。
        assert!(matches!(
            parse(r#"{"cmd":"sim-tool","name":"stretch"}"#),
            Ok(Control::SimTool { ref name, .. }) if name == "stretch"
        ));
        assert!(
            parse(r#"{"cmd":"sim-tool","name":"x","args":[1]}"#)
                .unwrap_err()
                .contains("JSON 对象")
        );
        assert!(parse(r#"{"cmd":"sim-tool"}"#).unwrap_err().contains("name"));
        // 帮助里写着 boot，这里就得认；回拨最多七天，再大也不会把墙钟减到溢出。
        const WEEK_MS: u64 = 7 * 86_400_000;
        assert!(matches!(
            parse(r#"{"cmd":"sim-session","what":"boot"}"#),
            Ok(Control::SimSession {
                what: Lifecycle::Boot,
                ago_ms: 0
            })
        ));
        assert!(matches!(
            parse(r#"{"cmd":"sim-session","what":"lock","ago_ms":18446744073709551615}"#),
            Ok(Control::SimSession {
                what: Lifecycle::Lock,
                ago_ms: WEEK_MS
            })
        ));
    }

    #[test]
    fn sim_session_backdates_without_underflow() {
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        // 回拨得比墙钟本身还久，事件时刻停在零点，不回绕成一个遥远的未来。
        let reply = handle(
            &mut app,
            Control::SimSession {
                what: Lifecycle::Suspend,
                ago_ms: u64::MAX,
            },
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let perception = app.world.perception();
        assert_eq!(perception.presence, Presence::Away);
        assert_eq!(perception.presence_since, UnixMs(0));
    }

    #[test]
    fn sim_drag_steps_add_up_for_negative_and_huge_deltas() {
        // 缩放成 1 倍、主屏 1920×1040，整窗 192×288，窗口夹在 (0..1728, 0..752)。
        for (dx, dy, want) in [
            (-7, -13, (493, 487)),
            (25, -100, (525, 400)),
            (i32::MIN, i32::MAX, (0, 752)),
            (214_000_000, -214_000_000, (1728, 0)),
        ] {
            let (mut app, _rx) = app(monitors(), Point::new(500, 500), None);
            let reply = handle(&mut app, Control::SimDrag { dx, dy });
            assert_eq!(reply["ok"], true, "{dx},{dy}: {reply}");
            assert_eq!(
                (reply["x"].as_i64(), reply["y"].as_i64()),
                (Some(i64::from(want.0)), Some(i64::from(want.1))),
                "{dx},{dy}"
            );
        }
    }

    #[test]
    fn clip_intersects_and_drops_the_empty_rest() {
        assert_eq!(
            clip(Rect::new(0, 0, 10, 10), Rect::new(5, 5, 10, 10)),
            Some(Rect::new(5, 5, 5, 5))
        );
        assert_eq!(
            clip(Rect::new(0, 0, 10, 10), Rect::new(10, 0, 10, 10)),
            None
        );
    }

    #[test]
    fn chat_is_trimmed_capped_and_needs_a_brain() {
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        let parsed = parse(r#"{"cmd":"chat","text":"  你好呀  "}"#).unwrap();
        assert!(matches!(parsed, Control::Chat { ref text } if text == "你好呀"));
        let long = "喵".repeat(MAX_CHAT_CHARS + 1);
        let err = parse(&format!(r#"{{"cmd":"chat","text":"{long}"}}"#)).unwrap_err();
        assert!(err.contains("话太长了"), "{err}");
        // 没配大模型时明确说原因，不是悄悄没反应。
        let reply = handle(
            &mut app,
            Control::Chat {
                text: "你好呀".into(),
            },
        );
        assert_eq!(reply["ok"], false);
        assert!(reply["error"].as_str().unwrap().contains("没配大模型"));
    }

    #[test]
    fn sim_password_parses_and_drives_cover_phase() {
        assert!(
            parse(r#"{"cmd":"sim-password"}"#)
                .unwrap_err()
                .contains("on")
        );
        assert!(
            parse(r#"{"cmd":"sim-password","on":"yes"}"#)
                .unwrap_err()
                .contains("on")
        );
        assert!(matches!(
            parse(r#"{"cmd":"sim-password","on":true}"#),
            Ok(Control::SimPassword { on: true })
        ));
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        let on_reply = handle(&mut app, Control::SimPassword { on: true });
        assert_eq!(on_reply["ok"], true, "{on_reply}");
        assert_eq!(on_reply["password_focus"], true);
        assert_eq!(on_reply["cover_phase"], "捂眼");
        assert!(app.world.perception().password_focus);
        let off_reply = handle(&mut app, Control::SimPassword { on: false });
        assert_eq!(off_reply["ok"], true, "{off_reply}");
        assert_eq!(off_reply["password_focus"], false);
        assert_eq!(off_reply["cover_phase"], "偷瞄");
        assert!(!app.world.perception().password_focus);
    }
}
