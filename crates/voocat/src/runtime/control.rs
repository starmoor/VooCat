//! 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。
//! 请求形如 `{"cmd":"status"}`，回复一律带 `ok`，失败时带 `error`。
//! `sim-` 开头的命令是测试用的注入入口，往后的事件回放测试也从这里进。

use std::{io, path::PathBuf};

use serde_json::{Value, json};
use whisker_core::{
    event::Event,
    geom::{Point, Rect},
    paths::display_path,
    perceive::{Lifecycle, WindowInfo},
    stats::Action,
    terrain::{JumpKind, SurfaceId},
    time::MonoMs,
};

use super::App;

mod parse;
#[cfg(test)]
mod tests;
pub(super) use parse::parse;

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
}

/// 同伴位置管道注入条目的上限，防止恶意或异常重复 ping 无限增长。
const MAX_PEER_PINGS: usize = 64;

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

fn onboard_reply(app: &mut App) -> Value {
    app.sync_onboard_ui();
    json!({
        "ok": true,
        "onboard": app.world.onboard_act().map(whisker_core::onboard::OnboardAct::as_str),
        "speech": app.world.speech(app.clock.mono()),
    })
}

pub(super) fn handle(app: &mut App, control: Control) -> Value {
    match control {
        Control::Status => super::status::status(app),
        Control::Stop { reason } => stop(app, &reason),
        Control::Shot { path, padding } => shot(app, path, padding),
        Control::Frame { path } => frame(app, path),
        Control::SimCursor { pos, secs } => {
            let until_ms = secs.saturating_mul(1000);
            app.cursor_override = Some((pos, override_until(app, secs)));
            json!({"ok": true, "until_ms": until_ms})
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
                    "wander": app.settings.wander.as_str(),
                    "window_terrain": app.settings.window_terrain,
                    "do_not_disturb": app.settings.do_not_disturb,
                    "gaze_mode": app.settings.gaze_mode.as_str(),
                })
            }
            Err(e) => error(&format!("设置读不出来：{e}")),
        },
        Control::SimSay { text, ms } => {
            app.world.say(text, app.clock.mono(), ms);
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
        Control::SimWindows { windows: None } => {
            app.windows_override = None;
            app.reset_fast_poll();
            let _ = app.world.take_terrain_recheck();
            let now = app.clock.mono();
            app.world.note_mono(now);
            let refreshed = match app.snapshot() {
                Ok(list) => {
                    app.snapshot_warned = false;
                    app.pending_real_snapshot = false;
                    app.last_snapshot = now;
                    if let Err(e) = feed_all(app, Event::Windows(list)) {
                        return error(&format!("恢复真实窗口快照出错：{e}"));
                    }
                    true
                }
                Err(e) => {
                    app.pending_real_snapshot = true;
                    app.focus_dirty = true;
                    app.logger
                        .warn("control", &format!("清除窗口注入后刷新快照失败：{e}"));
                    false
                }
            };
            json!({"ok": true, "cleared": true, "refreshed": refreshed})
        }
        Control::SimWindows {
            windows: Some(list),
        } => {
            let count = list.len();
            app.windows_override = Some(list.clone());
            app.pending_real_snapshot = false;
            app.reset_fast_poll();
            let _ = app.world.take_terrain_recheck();
            let now = app.clock.mono();
            app.last_snapshot = now;
            app.world.note_mono(now);
            match feed_all(app, Event::Windows(list)) {
                Err(e) => error(&format!("注入窗口列表出错：{e}")),
                Ok(()) => json!({"ok": true, "count": count, "cleared": false}),
            }
        }
        Control::SimJump { target } => {
            let now = app.clock.mono();
            match app.world.request_jump_route(target, now) {
                Ok(route) => {
                    app.reset_fast_poll();
                    let first = route.first();
                    let final_leg = route.last();
                    let kind = match first.kind {
                        JumpKind::JumpUp => "up",
                        JumpKind::HopAcross => "hop",
                        JumpKind::JumpDown => "down",
                    };
                    let (target_label, target_window) = match final_leg.target {
                        SurfaceId::WorkFloor(idx) => (format!("work_floor:{idx}"), None),
                        SurfaceId::WindowTop { id, .. } => (format!("window:{id}"), Some(id)),
                    };
                    json!({
                        "ok": true,
                        "kind": kind,
                        "target_label": target_label,
                        "target_window": target_window,
                        "target_seg": final_leg.target_seg,
                        "takeoff_x": first.takeoff_x,
                        "land_x": final_leg.land_x,
                        "land_y": final_leg.land_y,
                        "hops": route.len(),
                        "first_land_x": first.land_x,
                        "first_land_y": first.land_y,
                    })
                }
                Err(msg) => error(msg),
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
            let until = MonoMs(now.0.saturating_add(secs.saturating_mul(1000)));
            if id != app.id {
                app.peer_pings.retain(|(p, exp)| now <= *exp && p.id != id);
                if app.peer_pings.len() >= MAX_PEER_PINGS {
                    app.peer_pings.remove(0);
                }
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
            if let Err(e) = app.feed(vec![Event::Peers(peers)]) {
                app.logger
                    .warn("control", &format!("更新同伴列表失败：{e}"));
            }
            json!({"ok": true, "peers": count})
        }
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
            onboard_reply(app)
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
            onboard_reply(app)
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
            onboard_reply(app)
        }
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
    (r > l && bottom > t).then(|| Rect::new(l, t, r.saturating_sub(l), bottom.saturating_sub(t)))
}

pub(super) fn rect_json(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
}
