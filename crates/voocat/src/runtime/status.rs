//! 状态查询：把实例此刻的样子拼成一份 JSON，`voocat status` 与排障都看它。
//! 这里带出了前台窗口的标题，只留在本机，不能原样交给会出网的地方。

use serde_json::{Value, json};
use whisker_core::{
    pose::Pose,
    terrain::{Platform, SurfaceId},
    time::MonoMs,
};

use super::{App, control::rect_json};

pub(super) fn status(app: &App) -> Value {
    let mono = app.clock.mono();
    let pose = app.world.pose(mono);
    let rect = app.world.rect();
    let memory = match app.platform.memory() {
        Ok(m) => {
            json!({"working_set_bytes": m.working_set_bytes, "private_bytes": m.private_bytes})
        }
        Err(e) => json!({ "error": e.to_string() }),
    };
    let session = match app.platform.session() {
        Ok(s) => json!({"id": s.id, "interactive": s.interactive, "elevated": s.elevated}),
        Err(e) => json!({ "error": e.to_string() }),
    };
    let monitors: Vec<Value> = app
        .monitors
        .iter()
        .map(|m| json!({"bounds": rect_json(m.bounds), "work": rect_json(m.work), "primary": m.primary}))
        .collect();
    json!({
        "ok": true,
        "id": app.id,
        "pid": std::process::id(),
        "version": crate::cli::VERSION,
        "platform": app.platform.name(),
        "uptime_ms": mono.0.saturating_sub(app.started.0),
        "frames": app.frames,
        "scale": app.scale,
        "rect": rect_json(rect),
        "work": rect_json(app.world.work()),
        "click_through": app.world.click_through(),
        "monitor": app.monitor,
        "pose": pose_json(&pose),
        "gaze": gaze_json(app),
        "perception": perception_json(app),
        "behavior": app.world.behavior().label(),
        "support": support_json(app, mono),
        "dnd_span": app.world.dnd_blank_span().map(|(l, r)| json!([l, r])),
        "platforms": platforms_json(app, mono),
        "onboard": app
            .world
            .onboard_act()
            .map(whisker_core::onboard::OnboardAct::as_str),
        // 叫 notes 不叫 memory：同一份 JSON 顶上那个 memory 是进程的内存占用。
        "llm": app.brain
            .as_ref()
            .map(|b| json!({"pending": b.pending_count(), "notes": b.memory.notes.len()})),
        "mods": app.mods.active_count(),
        "peers": peers_json(app),
        "bio": bio_json(app),
        "affect": affect_json(app),
        "needs": needs_json(app),
        "settings": json!({
            "volume": app.settings.volume,
            "muted": app.settings.muted,
            "effective_volume": app.settings.effective_volume(),
            "wander": app.settings.wander.as_str(),
            "window_terrain": app.settings.window_terrain,
            "do_not_disturb": app.settings.do_not_disturb,
            "gaze_mode": app.settings.gaze_mode.as_str(),
        }),
        "speech": app.world.speech(mono).map(str::to_string),
        "memory": memory,
        "session": session,
        "monitors": monitors,
        "log": app.log_path,
    })
}

fn gaze_json(app: &App) -> Value {
    let target = app.world.gaze_target();
    let point = match target {
        whisker_core::gaze::GazeTarget::External(p) => Some(json!({"x": p.x, "y": p.y})),
        _ => None,
    };
    json!({
        "mode": app.world.gaze_mode().as_str(),
        "target": target.as_str(),
        "point": point,
    })
}

fn surface_json(id: SurfaceId) -> Value {
    match id {
        SurfaceId::WorkFloor(idx) => json!({"kind": "work_floor", "area": idx}),
        SurfaceId::WindowTop { id, pid } => json!({"kind": "window_top", "id": id, "pid": pid}),
    }
}

fn platform_json(p: &Platform, stable: bool) -> Value {
    json!({
        "surface": surface_json(p.id),
        "seg": p.seg,
        "y": p.y,
        "safe_l": p.safe_l,
        "safe_r": p.safe_r,
        "raw_l": p.raw_l,
        "raw_r": p.raw_r,
        "stable": stable,
    })
}

fn support_json(app: &App, mono: MonoMs) -> Value {
    let lost = app.world.support_lost();
    let terrain = app.world.terrain();
    match app.world.support_platform() {
        Some(p) => {
            let mut obj = platform_json(&p, terrain.is_stable(&p, mono));
            obj["lost"] = json!(lost);
            obj
        }
        None => match app.world.support() {
            Some(id) => json!({
                "surface": surface_json(id),
                "seg": Value::Null,
                "y": Value::Null,
                "safe_l": Value::Null,
                "safe_r": Value::Null,
                "raw_l": Value::Null,
                "raw_r": Value::Null,
                "stable": false,
                "lost": true,
            }),
            None => Value::Null,
        },
    }
}

fn platforms_json(app: &App, mono: MonoMs) -> Vec<Value> {
    let terrain = app.world.terrain();
    terrain
        .platforms()
        .iter()
        .map(|p| platform_json(p, terrain.is_stable(p, mono)))
        .collect()
}

/// 同伴猫现状。
fn peers_json(app: &App) -> Vec<Value> {
    app.world
        .peers()
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "x": p.pos.x,
                "y": p.pos.y,
                "head_x": p.head.x,
                "head_y": p.head.y,
                "facing_left": p.facing_left,
            })
        })
        .collect()
}

/// 基础身份信息：品种与年龄（无寿命死亡）。
pub(super) fn bio_json(app: &App) -> Value {
    let breed = app.world.breed();
    let age = app.world.age_months();
    json!({
        "breed": breed.as_str(),
        "breed_label": breed.label(),
        "age_months": (age * 10.0).round() / 10.0,
        "age_label": whisker_core::stats::format_age(age),
    })
}

/// 三元非对称瞬时情绪遥测。
pub(super) fn affect_json(app: &App) -> Value {
    let a = app.world.affect();
    json!({
        "label": a.label(),
        "joy": (a.joy * 1000.0).round() / 1000.0,
        "fear": (a.fear * 1000.0).round() / 1000.0,
        "anger": (a.anger * 1000.0).round() / 1000.0,
    })
}

/// 数值现状。
pub(super) fn needs_json(app: &App) -> Value {
    let n = app.world.needs();
    let p = app.world.personality();
    let lively = app.world.effective_lively();
    let lazy = app.world.effective_lazy();
    json!({
        "hunger": (n.hunger * 10.0).round() / 10.0,
        "thirst": (n.thirst * 10.0).round() / 10.0,
        "fatigue": (n.fatigue * 10.0).round() / 10.0,
        "weight": (n.weight * 10.0).round() / 10.0,
        "happiness": (n.happiness * 10.0).round() / 10.0,
        "health": (n.health * 10.0).round() / 10.0,
        "muscle": (n.muscle * 10.0).round() / 10.0,
        "body_weight_kg": (app.world.effective_body_weight_kg() * 100.0).round() / 100.0,
        "mood": (app.world.mood() * 100.0).round() / 100.0,
        "effective_lively": (lively * 10.0).round() / 10.0,
        "effective_lazy": (lazy * 10.0).round() / 10.0,
        "personality": {
            "label": app.world.personality_label(),
            "temperament": (p.temperament * 10.0).round() / 10.0,
            "affectionate": (p.affectionate * 10.0).round() / 10.0,
            "curious": (p.curious * 10.0).round() / 10.0,
        },
    })
}

/// 感知现状：在场、空闲、活跃度、焦点、工作累计。
pub(super) fn perception_json(app: &App) -> Value {
    let p = app.world.perception();
    let now = app.clock.unix();
    // 标题带隐私，默认只留本机，这里照实带出来是有意为之：控制管道按安全描述符只放行本用户、
    // SYSTEM 与管理员，又只能在同机上连，换来的是一条 status 就能核对焦点认得对不对。
    // 以后接大模型这类会出网的出口时，不能原样复用这段 JSON。
    let focus = p.focus.as_ref().map(|f| {
        json!({
            "app": f.app,
            "category": f.category.label(),
            "title": f.title,
            "since_ms": f.start.0,
            "for_ms": now.0.saturating_sub(f.start.0),
        })
    });
    json!({
        "presence": p.presence.label(),
        "idle_ms": p.idle_ms,
        "activity": (p.activity * 1000.0).round() / 1000.0,
        "cursor_speed": (p.cursor_speed * 10.0).round() / 10.0,
        "focus": focus,
        "work_minutes": app.world.work_ms() / 60_000,
        "windows": p.windows.len(),
        "input_available": p.input_available,
        "password_focus": p.password_focus,
        "cover_phase": app.world.cover_phase().label(),
        // 中枢身份看的是锁：锁攥在手里，别的实例就写不了使用记录。
        "usage_hub": app.usage_lock.is_some(),
        "sensors": app.sensors.as_ref().map(|s| json!({"keyboard": s.keyboard, "foreground": s.foreground, "session": s.session})),
    })
}

fn pose_json(p: &Pose) -> Value {
    json!({
        "flip": p.flip,
        "eye_open": p.eye_open,
        "gaze_x": p.gaze_x,
        "gaze_y": p.gaze_y,
        "cover_eyes": p.cover_eyes,
        "cover_peek": p.cover_peek,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests::{app, monitors};
    use whisker_core::geom::Point;

    #[test]
    fn status_keeps_llm_notes_apart_from_process_memory() {
        use crate::runtime::brain::{Brain, Memory};
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        app.brain = Some(Brain::fake(
            Memory {
                notes: vec!["主人爱喝咖啡".into()],
            },
            |_| unreachable!(),
        ));
        let reply = status(&app);
        assert_eq!(reply["llm"]["notes"], 1);
        assert_eq!(reply["llm"]["pending"], 0);
        // 同一份 JSON 里顶上的 memory 是进程的内存占用，大模型的记忆条数不能也叫 memory。
        assert!(reply["llm"].get("memory").is_none(), "{reply}");
        assert!(
            reply["memory"]["working_set_bytes"].is_u64() || reply["memory"]["error"].is_string()
        );
    }
}
