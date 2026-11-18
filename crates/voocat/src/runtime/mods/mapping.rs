//! mod 接线键值映射：把内核枚举、事件原因与信号稳定地翻成 mod 可读的脱敏键值与 JSON 片段。

use serde_json::{Value as Json, json};
use whisker_core::{
    behavior::{Behavior, SpeechKind},
    mind::Reason,
    perceive::{Lifecycle, Presence, Signal},
    pomodoro::PomodoroPhase,
    stats::Action,
    terrain::SurfaceId,
};
use whisker_mod::SpeechKindTag;

use super::MOD_SPEECH_MS;

pub(super) fn map_speech_kind(tag: SpeechKindTag) -> SpeechKind {
    match tag {
        SpeechKindTag::Passive => SpeechKind::Passive,
        SpeechKindTag::Interactive => SpeechKind::Interactive,
        SpeechKindTag::Ack => SpeechKind::AckRequired,
    }
}

pub(super) fn speech_duration_ms(kind: SpeechKind) -> u64 {
    if kind == SpeechKind::AckRequired {
        0
    } else {
        MOD_SPEECH_MS
    }
}

pub(super) fn behavior_key(behavior: Behavior) -> &'static str {
    match behavior {
        Behavior::Sleep => "sleep",
        Behavior::Idle => "idle",
        Behavior::Walk => "walk",
        Behavior::Watch => "watch",
        Behavior::ChaseCursor => "chase_cursor",
        Behavior::ChasePeer => "chase_peer",
        Behavior::Pounce => "pounce",
        Behavior::Type => "type",
        Behavior::Stretch => "stretch",
        Behavior::Greet => "greet",
        Behavior::Nuzzle => "nuzzle",
        Behavior::Held => "held",
        Behavior::Drop => "drop",
        Behavior::Groom => "groom",
        Behavior::Yawn => "yawn",
        Behavior::Jump => "jump",
        Behavior::Peek => "peek",
        Behavior::Knead => "knead",
    }
}

pub(super) fn surface_key(support: Option<SurfaceId>) -> &'static str {
    match support {
        Some(SurfaceId::WorkFloor(_)) => "ground",
        Some(SurfaceId::WindowTop { .. }) => "window_top",
        None => "air",
    }
}

pub(super) fn pomodoro_phase_key(phase: PomodoroPhase) -> &'static str {
    match phase {
        PomodoroPhase::Idle => "idle",
        PomodoroPhase::Focus => "focus",
        PomodoroPhase::Break => "break",
    }
}

/// 这一类话附带的字段，给钩子挑话用：离开了多久、哪一条提醒、主人做了什么。
pub(super) fn reason_detail(reason: &Reason) -> Json {
    match reason {
        Reason::Returned { minutes, .. } | Reason::Resumed { minutes, .. } => {
            json!({"minutes": minutes})
        }
        Reason::WorkStreak { minutes } => json!({"minutes": minutes}),
        Reason::Reminder { id } => json!({"id": id}),
        Reason::Petted { action } => json!({"action": action_key(*action)}),
        Reason::Water | Reason::Morning | Reason::Hungry | Reason::Thirsty | Reason::Flavor(_) => {
            json!({})
        }
    }
}

fn action_key(action: Action) -> &'static str {
    match action {
        Action::Eat => "eat",
        Action::Drink => "drink",
        Action::Play => "play",
        Action::Snack => "snack",
        Action::Pet => "pet",
        Action::Stretch => "stretch",
    }
}

pub(super) fn presence_key(presence: Presence) -> &'static str {
    match presence {
        Presence::Active => "active",
        Presence::Idle => "idle",
        Presence::Away => "away",
        Presence::Locked => "locked",
        Presence::Disconnected => "disconnected",
    }
}

/// 信号给 mod 看的名字与字段。
pub(super) fn signal_detail(signal: &Signal) -> (&'static str, Json) {
    match signal {
        Signal::PresenceChanged { from, to } => (
            "presence",
            json!({"from": presence_key(*from), "to": presence_key(*to)}),
        ),
        Signal::Returned(away) => (
            "returned",
            json!({"minutes": away.back.0.saturating_sub(away.left.0) / 60_000}),
        ),
        Signal::FocusCategoryChanged { from, to } => (
            "focus",
            json!({
                "from": from.map(|c| c.label()),
                "to": to.label(),
            }),
        ),
        Signal::WorkStreak(minutes) => ("work_streak", json!({"minutes": minutes})),
        Signal::Resumed { slept_ms } => ("resumed", json!({"minutes": slept_ms / 60_000})),
        Signal::Booted => ("booted", json!({})),
        Signal::Session(event) => (
            "session",
            json!({"event": match event {
                Lifecycle::Lock => "lock",
                Lifecycle::Unlock => "unlock",
                Lifecycle::RemoteConnect => "connect",
                Lifecycle::RemoteDisconnect => "disconnect",
                Lifecycle::Suspend => "suspend",
                Lifecycle::Resume => "resume",
                Lifecycle::Boot => "boot",
            }}),
        ),
    }
}
