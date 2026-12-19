//! 运行时提醒开箱/退场/隐私门控与非中枢门控单元测试。
//! 子模块导航：稍后提醒写盘广播与气泡按钮点击回归 click_and_restart。

mod click_and_restart;

use std::{thread, time::Instant};

use whisker_core::{
    behavior::SpeechKind, effect::Effect, event::Event, geom::Point, mind::Reason,
    onboard::OnboardAct, time::MonoMs,
};
use whisker_llm::ChatOutcome;

use super::*;
use crate::runtime::brain::{Ask, Brain, Memory};

#[test]
fn onboarding_queues_reminder_until_done_and_departing_skips_persist() {
    let dir = scratch_dir("onboard-depart");
    let path = dir.join("reminders.json");
    crate::reminders::update(&path, |entries| {
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r-onboard".into(),
            "欢迎后喝水".into(),
            1_000,
            "10:00".into(),
            false,
        ));
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r-depart".into(),
            "退场勿记".into(),
            1_000,
            "10:01".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();

    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.dirs = AppDirs { home: dir.clone() };
    app.reminders_path = path.clone();
    app.reload_reminders().unwrap();
    let now = app.clock.mono();
    app.feed(vec![Event::OnboardStart {
        act: OnboardAct::Settle,
        replay: true,
        name: "小橘".into(),
        now,
    }])
    .unwrap();
    assert!(app.world.is_onboarding());

    app.execute(Effect::Speak {
        reason: Reason::Reminder {
            id: "r-onboard".into(),
        },
        text: "欢迎后喝水".into(),
        ms: 5000,
    })
    .unwrap();
    assert!(app.active_reminder.is_none());
    assert_eq!(app.pending_reminders.len(), 1);
    assert!(!app.pending_reminders[0].fired_persisted);

    let mut last_tick = None;
    for _ in 0..80 {
        app.clock = app.clock.clone().aged(MonoMs(100));
        app.step(&rx, &mut last_tick).unwrap();
        if !app.world.is_onboarding() && app.active_reminder.is_some() {
            break;
        }
    }
    assert!(!app.world.is_onboarding(), "开箱应已结束");
    assert_eq!(active_id(&app), Some("r-onboard"));
    assert!(app.active_reminder.as_ref().unwrap().fired_persisted);
    assert_eq!(
        app.world.speech_bubble(app.clock.mono()),
        Some(("欢迎后喝水", SpeechKind::AckRequired))
    );

    // 退场期间触发的提醒不得落盘也不得入队。
    let t_quit = app.clock.mono();
    app.feed(vec![Event::RequestQuit {
        reason: "test".into(),
        now: t_quit,
    }])
    .unwrap();
    assert!(app.world.is_departing());
    app.execute(Effect::Speak {
        reason: Reason::Reminder {
            id: "r-depart".into(),
        },
        text: "退场勿记".into(),
        ms: 5000,
    })
    .unwrap();
    assert!(!app.pending_reminders.iter().any(|p| p.id == "r-depart"));

    if let Some(worker) = app.worker.as_mut() {
        assert!(worker.shutdown(Duration::from_secs(2)));
    }
    let saved = crate::reminders::load(&path).unwrap();
    let onboard = saved.iter().find(|e| e.id == "r-onboard").unwrap();
    assert!(onboard.last_fired_ms.is_some());
    assert_eq!(onboard.to.as_deref(), Some("once"));
    let depart = saved.iter().find(|e| e.id == "r-depart").unwrap();
    assert!(depart.last_fired_ms.is_none());
    assert!(depart.last_fired_day.is_none());
    assert_eq!(depart.to.as_deref(), Some("once"));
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
    assert!(app.active_reminder.is_none());
    assert_eq!(app.pending_reminders.len(), 1);

    app.feed(vec![Event::PasswordFocus {
        focused: false,
        now,
    }])
    .unwrap();
    for step in 1..=60 {
        app.feed(vec![Event::Tick {
            now: MonoMs(now.0 + step * 100),
        }])
        .unwrap();
    }
    app.maybe_restore_pending_reminder();
    assert_eq!(active_id(&app), Some("r1"));
    assert_eq!(
        app.world.speech_bubble(MonoMs(now.0 + 6000)),
        Some(("吃药", SpeechKind::AckRequired))
    );
}

#[test]
fn non_hub_gating_disables_manual_reminders_until_enabled() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.world.set_reminders_enabled(false);
    assert!(app.usage_lock.is_none());
    let became = app.try_become_hub(true);
    if became {
        assert!(app.usage_lock.is_some());
    }
}

pub(super) fn wait_reload_broadcast(a: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while a.take_reload_broadcasts() == 0 {
        a.poll_worker();
        assert!(Instant::now() < deadline, "等待后台写盘与广播超时");
        thread::sleep(Duration::from_millis(5));
    }
}
