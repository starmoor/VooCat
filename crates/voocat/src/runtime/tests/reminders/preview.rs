//! 运行时提醒气泡在大模型改写、流式预览与非提醒确认并发时的挂起恢复测试。

use std::{sync::mpsc, thread, time::Instant};

use whisker_core::{behavior::SpeechKind, event::Event, geom::Point, mind::Reason, time::MonoMs};
use whisker_llm::ChatOutcome;

use crate::runtime::{
    brain::{Ask, Brain, Memory},
    tests::{Duration, app, monitors},
};

#[test]
fn preview_and_non_reminder_react_respect_ack_and_park_keeps_rewritten_text() {
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let now = app.clock.mono();

    assert!(app.queue_or_show_reminder("r1".into(), "喝水".into(), 5000));
    // 大模型改写 r1 时同步刷新 active_reminder.text。
    app.use_brain_reply(
        Ask::React {
            reason: Reason::Reminder { id: "r1".into() },
            fallback: "喝水".into(),
            ms: 5000,
        },
        ChatOutcome {
            content: "主人快喝口温水呀～".into(),
            ..ChatOutcome::default()
        },
    );
    assert_eq!(
        app.active_reminder.as_ref().map(|r| r.text.as_str()),
        Some("主人快喝口温水呀～")
    );
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("主人快喝口温水呀～", SpeechKind::AckRequired))
    );

    // 非提醒 Ask::React 即使 fallback 与当前提醒文案相同，也不得覆盖活跃提醒。
    app.use_brain_reply(
        Ask::React {
            reason: Reason::Water,
            fallback: "主人快喝口温水呀～".into(),
            ms: 5000,
        },
        ChatOutcome {
            content: "不该覆盖".into(),
            ..ChatOutcome::default()
        },
    );
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("主人快喝口温水呀～", SpeechKind::AckRequired))
    );

    // 即使 world.speech 临时为空，park_active_reminder 仍保留改写后的文案并可恢复。
    app.world.dismiss_bubble();
    assert!(app.world.speech(now).is_none());
    app.park_active_reminder();
    assert!(app.active_reminder.is_none());
    assert_eq!(app.pending_reminders.len(), 1);
    assert_eq!(app.pending_reminders[0].text, "主人快喝口温水呀～");
    assert!(app.pending_reminders[0].fired_persisted);
    app.maybe_restore_pending_reminder();
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("主人快喝口温水呀～", SpeechKind::AckRequired))
    );

    // 流式 preview 到达时先暂存 r1，待气泡清空后恢复改写后的 r1。
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    app.brain = Some(Brain::fake_streaming(
        Memory::default(),
        move |_job, on_delta| {
            on_delta("喵，");
            let _ = gate_rx.recv();
            Ok(ChatOutcome {
                content: "喵，我在".into(),
                ..ChatOutcome::default()
            })
        },
    ));
    let local = app.local_now();
    assert!(app.brain.as_mut().unwrap().ask(
        &app.world,
        local,
        Ask::Chat {
            text: "在吗".into()
        }
    ));
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.world.speech(app.clock.mono()) != Some("喵，") {
        assert!(Instant::now() < deadline, "等待流式 preview 超时");
        app.poll_brain();
        thread::sleep(Duration::from_millis(5));
    }
    assert!(app.active_reminder.is_none());
    assert_eq!(app.pending_reminders.len(), 1);
    assert_eq!(app.pending_reminders[0].text, "主人快喝口温水呀～");
    drop(gate_tx);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.brain.as_ref().unwrap().pending_count() > 0 {
        assert!(Instant::now() < deadline, "等待聊天完成超时");
        app.poll_brain();
        thread::sleep(Duration::from_millis(5));
    }
    app.poll_brain();
    app.clock = app.clock.clone().aged(MonoMs(7_000));
    app.maybe_restore_pending_reminder();
    assert_eq!(
        app.world.speech_bubble(app.clock.mono()),
        Some(("主人快喝口温水呀～", SpeechKind::AckRequired))
    );

    // 流式 preview 不得覆盖非提醒 AckRequired 气泡。
    app.feed(vec![Event::BubbleAck]).unwrap();
    let t_pomo = app.clock.mono();
    app.world
        .say_with_kind("专注完成", SpeechKind::AckRequired, t_pomo, 1000);
    let (sent_tx, sent_rx) = mpsc::channel::<()>();
    let (gate2_tx, gate2_rx) = mpsc::channel::<()>();
    app.brain = Some(Brain::fake_streaming(
        Memory::default(),
        move |_job, on_delta| {
            on_delta("不该盖");
            let _ = sent_tx.send(());
            let _ = gate2_rx.recv();
            Ok(ChatOutcome {
                content: "完成".into(),
                ..ChatOutcome::default()
            })
        },
    ));
    assert!(
        app.brain
            .as_mut()
            .unwrap()
            .ask(&app.world, local, Ask::Chat { text: "嗨".into() })
    );
    sent_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    app.poll_brain();
    assert_eq!(
        app.world.speech_bubble(app.clock.mono()),
        Some(("专注完成", SpeechKind::AckRequired))
    );
    drop(gate2_tx);
}
