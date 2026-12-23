//! 状态查询中的身份、情绪、需求、感知与姿态 JSON 序列化辅助。

use serde_json::{Value, json};
use whisker_core::pose::Pose;

use super::App;

/// 基础身份信息：品种与年龄（无寿命死亡）。
pub(in crate::runtime) fn bio_json(app: &App) -> Value {
    let breed = app.world.breed();
    let age = app.world.age_months();
    json!({
        "breed": breed.as_str(),
        "breed_label": breed.label(),
        "age_months": (age * 10.0).round() / 10.0,
        "age_label": whisker_core::stats::format_age(age),
    })
}

/// Phase 2 T6 调试面板四分区只读摘要（`BioTuning` 仅内存覆盖、计算型指南与最近 `target = "bio"` 审计流）。
pub(in crate::runtime) fn bio_debug_json(app: &App) -> Value {
    let snap = app.build_bio_debug_snapshot();
    let panel = crate::runtime::driver::BioDebugPanelView::from_snapshot(&snap);
    json!({
        "overridden": snap.tuning.is_overridden(),
        "override_banner": panel.override_banner,
        "growth_pace": snap.tuning.growth_pace,
        "guide": snap.guide.summary_lines(),
        "recent_bio_logs": snap
            .telemetry
            .recent_bio_logs
            .iter()
            .map(whisker_platform::bio_debug::BioAuditEntry::format_line)
            .collect::<Vec<_>>(),
        "panel": panel.to_json(),
    })
}

/// 三元非对称瞬时情绪遥测。
pub(in crate::runtime) fn affect_json(app: &App) -> Value {
    let a = app.world.affect();
    json!({
        "label": a.label(),
        "joy": (a.joy * 1000.0).round() / 1000.0,
        "fear": (a.fear * 1000.0).round() / 1000.0,
        "anger": (a.anger * 1000.0).round() / 1000.0,
    })
}

/// 数值现状。
pub(in crate::runtime) fn needs_json(app: &App) -> Value {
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
pub(in crate::runtime) fn perception_json(app: &App) -> Value {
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

pub(super) fn pose_json(p: &Pose) -> Value {
    json!({
        "flip": p.flip,
        "eye_open": p.eye_open,
        "gaze_x": p.gaze_x,
        "gaze_y": p.gaze_y,
        "cover_eyes": p.cover_eyes,
        "cover_peek": p.cover_peek,
    })
}
