//! 控制指令派发与事件投递：将解析后的 `Control` 分发给 `App` 各子系统并返回 JSON 回复。

use serde_json::{Value, json};
use whisker_core::{event::Event, time::MonoMs};

use super::{
    App, Control, bio_debug, dump_terrain, env_act, error, frame, laser, nest_pawprints, peek_box,
    peer_skit, pomodoro, shot, sim, timer_pedometer, treat, water_bowl_todo, weather, yarn,
};

fn override_until(app: &App, secs: u64) -> MonoMs {
    MonoMs(app.clock.mono().0.saturating_add(secs.saturating_mul(1000)))
}

/// 喂入单个事件并执行全部效果，不因中途失败而短路，返回最后一条错误信息。
pub(super) fn feed_all(app: &mut App, event: Event) -> Result<(), String> {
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

pub(in crate::runtime) fn handle(app: &mut App, control: Control) -> Value {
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
            let queued = brain.ask(&app.world, local, crate::runtime::brain::Ask::Chat { text });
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
            Ok(()) => json!({"ok": true, "needs": crate::runtime::status::needs_json(app)}),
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
        Control::SimLaser(action) => laser::handle(app, action),
        Control::SimPeekBox(action) => peek_box::handle(app, action),
        Control::SimTreat(action) => treat::handle(app, action),
        Control::SimYarn(action) => yarn::handle(app, action),
        Control::SimWeather(action) => weather::handle(app, action),
        Control::SimEnv(action) => env_act::handle(app, action),
        Control::SimNest(action) => nest_pawprints::handle_nest(app, action),
        Control::SimPawprints => nest_pawprints::handle_pawprints(app),
        Control::SimSkit(action) => peer_skit::handle(app, action),
        Control::SimTimer(action) => timer_pedometer::handle_timer(app, action),
        Control::SimPedometer => timer_pedometer::handle_pedometer(app),
        Control::SimDrink => water_bowl_todo::handle_drink(app),
        Control::SimTodoClear => water_bowl_todo::handle_todo_clear(app),
        Control::SimResetProps => water_bowl_todo::handle_reset_props(app),
        Control::SimBreathe { enable } => water_bowl_todo::handle_breathe(app, enable),
        Control::SimPlant(action) => water_bowl_todo::handle_plant(app, action),
        Control::SimMilestone { tier } => water_bowl_todo::handle_milestone_egg(app, tier),
        Control::SimEngagement => water_bowl_todo::handle_engagement(app),
        Control::BioDebug(cmd) => bio_debug::handle(app, cmd),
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
