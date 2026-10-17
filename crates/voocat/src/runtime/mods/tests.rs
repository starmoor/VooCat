//! 运行时 mod 接线层的事件与原因键值映射单元测试。

use whisker_core::mind::FlavorReason;

use super::*;
use whisker_core::mind::Back;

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
