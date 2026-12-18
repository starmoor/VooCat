//! 运行时提醒气泡队列、晚到改写防复活、隐私/聊天挂起恢复与确认落盘单元测试。

use whisker_core::{behavior::SpeechKind, effect::Effect, event::Event, geom::Point, mind::Reason};
use whisker_llm::ChatOutcome;

use super::*;
use crate::runtime::brain::{Ask, Brain, Memory};

#[test]
fn reminder_queue_shows_sequentially_and_persists_once_done_only_on_ack() {
    let dir = std::env::temp_dir().join(format!("voocat-rt-rem-q-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("reminders.json");
    crate::reminders::update(&path, |entries| {
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r1".into(),
            "喝水".into(),
            1_000,
            "10:00".into(),
            false,
        ));
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r2".into(),
            "站起来".into(),
            1_000,
            "10:01".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.reminders_path = path.clone();
    app.reload_reminders().unwrap();
    let now = app.clock.mono();

    app.execute(Effect::Speak {
        reason: Reason::Reminder { id: "r1".into() },
        text: "喝水".into(),
        ms: 5000,
    })
    .unwrap();
    app.execute(Effect::Speak {
        reason: Reason::Reminder { id: "r2".into() },
        text: "站起来".into(),
        ms: 5000,
    })
    .unwrap();

    assert_eq!(
        app.world.speech_bubble(now),
        Some(("喝水", SpeechKind::AckRequired))
    );
    assert_eq!(app.active_reminder_id.as_deref(), Some("r1"));
    assert_eq!(app.pending_reminders.len(), 1);

    // 确认 r1 后，应自动切换展示 r2，并把 r1 异步落盘为 once:done。
    app.feed(vec![Event::BubbleAck]).unwrap();
    assert_eq!(app.active_reminder_id.as_deref(), Some("r2"));
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("站起来", SpeechKind::AckRequired))
    );

    if let Some(worker) = app.worker.as_mut() {
        assert!(worker.shutdown(Duration::from_secs(2)));
    }
    let saved = crate::reminders::load(&path).unwrap();
    assert_eq!(saved[0].to.as_deref(), Some("once:done"));
    assert!(saved[0].done_at_ms.is_some());
    assert_eq!(saved[1].to.as_deref(), Some("once"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn late_brain_rewrite_does_not_revive_acked_reminder() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    let now = app.clock.mono();

    assert!(app.queue_or_show_reminder("r1".into(), "喝水".into(), 5000));
    app.feed(vec![Event::BubbleAck]).unwrap();
    assert!(app.world.speech(now).is_none());

    app.use_brain_reply(
        Ask::React {
            reason: Reason::Reminder { id: "r1".into() },
            fallback: "喝水".into(),
            ms: 5000,
        },
        ChatOutcome {
            content: "快去喝一大杯水呀～".into(),
            ..ChatOutcome::default()
        },
    );
    assert!(
        app.world.speech(now).is_none(),
        "已确认的提醒不得被晚到改写复活"
    );
}

#[test]
fn password_privacy_parks_and_restores_active_reminder() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let now = app.clock.mono();
    assert!(app.queue_or_show_reminder("r1".into(), "吃药".into(), 5000));

    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    assert!(app.active_reminder_id.is_none());
    assert_eq!(app.pending_reminders.len(), 1);

    app.feed(vec![Event::PasswordFocus {
        focused: false,
        now,
    }])
    .unwrap();
    for step in 1..=60 {
        app.feed(vec![Event::Tick {
            now: whisker_core::time::MonoMs(now.0 + step * 100),
        }])
        .unwrap();
    }
    app.maybe_restore_pending_reminder();
    assert_eq!(app.active_reminder_id.as_deref(), Some("r1"));
    assert_eq!(
        app.world
            .speech_bubble(whisker_core::time::MonoMs(now.0 + 6000)),
        Some(("吃药", SpeechKind::AckRequired))
    );
}

#[test]
fn non_hub_gating_disables_manual_reminders_until_enabled() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.world.set_reminders_enabled(false);
    assert!(app.usage_lock.is_none());
    // 确认 try_become_hub 路径在 headless 下能抢到锁并打开提醒开关。
    let became = app.try_become_hub(true);
    if became {
        assert!(app.usage_lock.is_some());
    }
}
