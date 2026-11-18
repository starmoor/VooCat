//! 运行时 mod 接线层的事件与原因键值映射单元测试。

use whisker_core::{
    mind::{Back, FlavorReason},
    perceive::{Lifecycle, Presence},
};
use whisker_mod::SpeechKindTag;

use super::*;

#[test]
fn every_reason_has_its_own_key_a_mod_can_match() {
    let mut reasons = vec![
        Reason::Returned {
            minutes: 1,
            back: Back::Lunch,
        },
        Reason::Returned {
            minutes: 1,
            back: Back::Dinner,
        },
        Reason::Returned {
            minutes: 300,
            back: Back::Long,
        },
        Reason::Returned {
            minutes: 1,
            back: Back::Short,
        },
        Reason::WorkStreak { minutes: 15 },
        Reason::Resumed { minutes: 60 },
        Reason::Water,
        Reason::Morning,
        Reason::Reminder { id: "r1".into() },
        Reason::Hungry,
        Reason::Thirsty,
        Reason::Petted {
            action: Action::Pet,
        },
    ];
    reasons.extend(FlavorReason::ALL.into_iter().map(Reason::Flavor));
    let keys: Vec<_> = reasons.iter().map(Reason::key).collect();
    assert_eq!(
        keys,
        [
            "returned_lunch",
            "returned_dinner",
            "returned_long",
            "returned",
            "work_streak",
            "resumed",
            "water",
            "morning",
            "reminder",
            "hungry",
            "thirsty",
            "petted",
            "held_calm",
            "held_struggle",
            "dropped",
            "sneeze",
            "stumble",
            "tail_glance",
            "type_mash",
            "groom_pause",
            "groom",
            "yawn",
            "dizzy"
        ]
    );
    // 两类原因不能撞名，否则默认台词的 mod 会把话配错。
    for (index, key) in keys.iter().enumerate() {
        assert!(!keys[..index].contains(key), "{key}");
    }
    assert_eq!(presence_key(Presence::Active), "active");
    assert_eq!(presence_key(Presence::Disconnected), "disconnected");
}

#[test]
fn signal_details_carry_the_minutes_mods_need() {
    let (_, returned) = signal_detail(&Signal::Returned(Box::new(whisker_core::perceive::Away {
        left: whisker_core::time::UnixMs(1_000),
        back: whisker_core::time::UnixMs(95 * 60_000 + 1_000),
    })));
    assert_eq!(returned, json!({"minutes": 95}));
    let (name, resumed) = signal_detail(&Signal::Resumed {
        slept_ms: 3 * 3_600_000 + 59_999,
    });
    assert_eq!(name, "resumed");
    assert_eq!(resumed, json!({"minutes": 180}));
    let (name, session) = signal_detail(&Signal::Session(Lifecycle::RemoteDisconnect));
    assert_eq!(name, "session");
    assert_eq!(session, json!({"event": "disconnect"}));
    let (name, booted) = signal_detail(&Signal::Booted);
    assert_eq!(name, "booted");
    assert_eq!(booted, json!({}));
}

#[test]
fn rich_mod_state_and_flavor_detail_are_complete_and_sanitized() {
    use crate::runtime::tests::{app, monitors};
    use whisker_core::{apps::Category, geom::Point, time::UnixMs};

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let secret_title = "机密财务报表-secret-999.xlsx";
    let secret_path = r"C:\Users\Nate\Secret\Payroll.exe";
    app.feed(vec![Event::Focus {
        exe: secret_path.into(),
        title: secret_title.into(),
        category: Category::Work,
        pid: 42,
        rect: None,
        now: UnixMs(10_000),
    }])
    .unwrap();
    app.settings.do_not_disturb = true;

    app.refresh_mod_state();
    let state = app.mods.state.borrow().clone();
    assert!(state["behavior_key"].is_string());
    assert!(state["affect"]["joy"].is_number());
    assert!(state["affect"]["fear"].is_number());
    assert!(state["affect"]["anger"].is_number());
    assert!(state["profile"]["breed"].is_string());
    assert!(state["profile"]["age_months"].is_number());
    assert!(state["profile"]["effective_lively"].is_number());
    assert!(matches!(
        state["surface"].as_str(),
        Some("ground" | "window_top" | "air")
    ));
    assert_eq!(state["do_not_disturb"], true);
    assert_eq!(state["pomodoro"]["phase"], "idle");
    assert_eq!(state["pomodoro"]["paused"], false);
    assert_eq!(state["pomodoro"]["quiet_focus"], false);
    // 严禁把原始窗口标题放进 mod 状态快照。
    assert!(!state.to_string().contains(secret_title));

    // Flavor 脱敏微上下文 detail：只含类目标签、工作分钟、支撑面与番茄钟阶段，绝不泄露标题或路径。
    let detail = app.speech_detail(&Reason::Flavor(FlavorReason::Yawn));
    assert_eq!(detail["focus_category"], "工作");
    assert!(detail["work_minutes"].is_number());
    assert!(detail["surface"].is_string());
    assert_eq!(detail["pomodoro_phase"], "idle");
    let serialized = detail.to_string();
    assert!(!serialized.contains(secret_title));
    assert!(!serialized.contains(secret_path));
    assert!(!serialized.contains("Payroll"));
}

#[test]
fn mod_say_with_kind_sets_bubble_kind_and_queues_without_overwriting() {
    use crate::runtime::tests::{app, monitors};
    use whisker_core::geom::Point;

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.apply_mod_intents(
        "test",
        vec![
            Intent::SayWithKind {
                text: "休息一下吧".into(),
                kind: SpeechKindTag::Ack,
            },
            Intent::SayWithKind {
                text: "排队的第二句".into(),
                kind: SpeechKindTag::Interactive,
            },
        ],
    );
    let now = app.clock.mono();
    let (text, kind) = app.world.speech_bubble(now).unwrap();
    assert_eq!(text, "休息一下吧");
    assert_eq!(kind, SpeechKind::AckRequired);
    assert_eq!(app.mods.queued(), vec!["排队的第二句"]);
}
