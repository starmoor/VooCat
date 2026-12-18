//! 控制协议测试注入与开箱模拟处理：拖动、窗口列表、连续跳跃、同伴广播与开箱交互。

use serde_json::{Value, json};
use whisker_core::{
    event::Event,
    geom::Point,
    perceive::WindowInfo,
    terrain::{JumpKind, SurfaceId},
    time::MonoMs,
};

use super::{App, error, feed_all};

/// 同伴位置管道注入条目的上限，防止恶意或异常重复 ping 无限增长。
const MAX_PEER_PINGS: usize = 64;

fn onboard_reply(app: &mut App) -> Value {
    app.sync_onboard_ui();
    json!({
        "ok": true,
        "onboard": app.world.onboard_act().map(whisker_core::onboard::OnboardAct::as_str),
        "speech": app.world.speech(app.clock.mono()),
    })
}

pub(super) fn sim_drag(app: &mut App, dx: i32, dy: i32, hold_ms: u64) -> Value {
    let start = app
        .polled_cursor()
        .ok()
        .flatten()
        .unwrap_or_else(|| app.world.head_center());
    let outcome = feed_all(app, Event::DragStart { pos: start }).and_then(|()| {
        let (dx, dy) = (i64::from(dx), i64::from(dy));
        for i in 1..=10 {
            let step = Event::DragDelta {
                dx: (dx * i / 10 - dx * (i - 1) / 10) as i32,
                dy: (dy * i / 10 - dy * (i - 1) / 10) as i32,
            };
            if let Err(e) = feed_all(app, step) {
                app.pending_drag_release = None;
                let _ = feed_all(app, Event::DragEnd);
                return Err(e);
            }
        }
        if hold_ms == 0 {
            app.pending_drag_release = None;
            return feed_all(app, Event::DragEnd);
        }
        app.pending_drag_release = Some(MonoMs(app.clock.mono().0.saturating_add(hold_ms)));
        Ok(())
    });
    match outcome {
        Ok(()) if hold_ms > 0 => json!({
            "ok": true,
            "x": app.world.pos.x,
            "y": app.world.pos.y,
            "holding_ms": hold_ms
        }),
        Ok(()) => json!({"ok": true, "x": app.world.pos.x, "y": app.world.pos.y}),
        Err(e) => error(&format!("模拟拖动出错：{e}")),
    }
}

pub(super) fn sim_windows(app: &mut App, windows: Option<Vec<WindowInfo>>) -> Value {
    let Some(list) = windows else {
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
        return json!({"ok": true, "cleared": true, "refreshed": refreshed});
    };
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

pub(super) fn sim_jump(app: &mut App, target: Option<u64>) -> Value {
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
        Err(reason) => json!({
            "ok": false,
            "error": reason.message(),
            "reason": reason.code(),
        }),
    }
}

pub(super) fn peer_ping(
    app: &mut App,
    id: String,
    pos: Point,
    head: Point,
    facing_left: bool,
    secs: u64,
) -> Value {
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
                sleeping: false,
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

pub(super) fn sim_onboard(
    app: &mut App,
    act: whisker_core::onboard::OnboardAct,
    replay: Option<bool>,
) -> Value {
    let now = app.clock.mono();
    let ev = if replay.is_some() || !app.world.is_onboarding() {
        app.pending_onboard_call = None;
        app.reset_onboard_models();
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

pub(super) fn sim_text(
    app: &mut App,
    text: Option<String>,
    confirm: bool,
    skip: bool,
    focus: bool,
) -> Value {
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

pub(super) fn sim_call(
    app: &mut App,
    planet: Option<String>,
    key: String,
    base_url: String,
    model: String,
    keep: bool,
    skip: bool,
) -> Value {
    let res = if skip {
        app.pending_onboard_call = None;
        app.reset_onboard_models();
        app.feed(vec![Event::OnboardInput {
            input: whisker_core::onboard::OnboardInput::CallSkip,
        }])
    } else if keep {
        app.feed(vec![Event::OnboardInput {
            input: whisker_core::onboard::OnboardInput::CallKeep,
        }])
    } else {
        let raw_planet = planet.as_deref().unwrap_or("deepseek");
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
