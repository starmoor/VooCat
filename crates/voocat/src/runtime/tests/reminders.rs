//! 运行时提醒气泡队列与非提醒确认互不干扰单元测试。
//! 子模块导航：流式预览与大模型改写挂起恢复测试 `preview`、开箱/退场/隐私门控、稍后提醒写盘广播与气泡点击全链路测试 `snooze`。

use std::path::PathBuf;

use whisker_core::{
    apps::Category,
    behavior::SpeechKind,
    effect::Effect,
    event::Event,
    geom::Point,
    mind::Reason,
    time::{MonoMs, UnixMs, local_parts},
};

use super::*;

mod preview;
mod snooze;

fn scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voocat-rt-rem-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn afternoon_offset(unix: UnixMs) -> i32 {
    let (_, local) = local_parts(unix, 0);
    ((15 * 3600i64 - i64::from(local.0)).rem_euclid(86_400)) as i32
}

fn focus_editor(inst: &mut App, now: UnixMs) {
    inst.feed(vec![Event::Focus {
        exe: "code.exe".into(),
        title: "editor".into(),
        category: Category::Work,
        rect: None,
        pid: 1,
        now,
    }])
    .unwrap();
}

fn observe_at(inst: &mut App, now: UnixMs, mono: MonoMs, offset_secs: i32) {
    inst.feed(vec![Event::Observe {
        now,
        mono,
        idle_ms: 0,
        offset_secs,
    }])
    .unwrap();
}

fn active_id(inst: &App) -> Option<&str> {
    inst.active_reminder.as_ref().map(|r| r.id.as_str())
}

#[test]
fn reminder_queue_via_observe_keeps_r1_until_ack_and_restores_misshown() {
    let dir = scratch_dir("observe-q");
    let path = dir.join("reminders.json");
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let t1 = UnixMs(1_700_000_000_000);
    let t2 = UnixMs(t1.0 + 60_000);
    let offset = afternoon_offset(t1);
    crate::reminders::update(&path, |entries| {
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r1".into(),
            "喝水".into(),
            t1.0,
            "15:00".into(),
            false,
        ));
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r2".into(),
            "站起来".into(),
            t2.0,
            "15:01".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();
    app.reminders_path = path.clone();
    app.reload_reminders().unwrap();
    focus_editor(&mut app, t1);
    let m1 = app.clock.mono();
    observe_at(&mut app, t1, m1, offset);
    assert_eq!(
        app.world.speech_bubble(m1),
        Some(("喝水", SpeechKind::AckRequired))
    );
    assert_eq!(app.world.bubble_reminder_id(m1), Some("r1"));
    assert_eq!(active_id(&app), Some("r1"));
    assert!(app.active_reminder.as_ref().unwrap().fired_persisted);

    // 60 秒后 r2 经 Event::Observe 触发：World 侧不得覆盖 r1，r2 入队等待。
    app.clock = app.clock.clone().aged(MonoMs(60_000));
    let m2 = app.clock.mono();
    observe_at(&mut app, t2, m2, offset);
    assert_eq!(
        app.world.speech_bubble(m2),
        Some(("喝水", SpeechKind::AckRequired))
    );
    assert_eq!(app.world.bubble_reminder_id(m2), Some("r1"));
    assert_eq!(active_id(&app), Some("r1"));
    assert_eq!(app.pending_reminders.len(), 1);
    assert_eq!(app.pending_reminders[0].id, "r2");
    assert!(!app.pending_reminders[0].fired_persisted);

    // 防御路径：即便外部在 queue_or_show_reminder 前误挂了 r3，也应恢复 r1 气泡并把 r3 入队。
    app.world.say_reminder("r3", "误挂", m2);
    app.execute(Effect::Speak {
        reason: Reason::Reminder { id: "r3".into() },
        text: "误挂".into(),
        ms: 5000,
    })
    .unwrap();
    assert_eq!(app.world.bubble_reminder_id(m2), Some("r1"));
    assert_eq!(
        app.world.speech_bubble(m2),
        Some(("喝水", SpeechKind::AckRequired))
    );
    assert_eq!(app.pending_reminders.len(), 2);

    // 确认 r1 后仅消费 r1 并自动展示 r2。
    app.feed(vec![Event::BubbleAck]).unwrap();
    assert_eq!(active_id(&app), Some("r2"));
    assert!(app.active_reminder.as_ref().unwrap().fired_persisted);
    assert_eq!(
        app.world.speech_bubble(m2),
        Some(("站起来", SpeechKind::AckRequired))
    );
    assert_eq!(app.world.bubble_reminder_id(m2), Some("r2"));

    if let Some(worker) = app.worker.as_mut() {
        assert!(worker.shutdown(Duration::from_secs(2)));
    }
    let saved = crate::reminders::load(&path).unwrap();
    assert_eq!(saved[0].to.as_deref(), Some("once:done"));
    assert!(saved[0].done_at_ms.is_some());
    assert_eq!(saved[1].to.as_deref(), Some("once"));
    assert!(saved[1].last_fired_ms.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn non_reminder_ack_does_not_consume_active_or_overwrite_pomodoro_bubble() {
    let dir = scratch_dir("non-rem-ack");
    let path = dir.join("reminders.json");
    crate::reminders::update(&path, |entries| {
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r1".into(),
            "喝水".into(),
            1_000,
            "10:00".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();

    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    app.reminders_path = path.clone();
    app.reload_reminders().unwrap();
    let now = app.clock.mono();

    // 1. r1 活跃时若当前气泡被非提醒 AckRequired（如番茄钟）占住，点 BubbleAck 只能关掉番茄钟并恢复 r1。
    assert!(app.queue_or_show_reminder("r1".into(), "喝水".into(), 5000));
    app.world
        .say_with_kind("番茄钟结束", SpeechKind::AckRequired, now, 1000);
    assert_eq!(app.world.bubble_reminder_id(now), None);

    app.feed(vec![Event::BubbleAck]).unwrap();
    assert_eq!(
        active_id(&app),
        Some("r1"),
        "关闭非提醒确认气泡不得消费活跃提醒"
    );
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("喝水", SpeechKind::AckRequired))
    );
    assert_eq!(app.world.bubble_reminder_id(now), Some("r1"));
    // 落盘此时仍未完成；等匹配 bubble_reminder_id 后再确认才标 once:done。
    app.feed(vec![Event::BubbleAck]).unwrap();
    assert!(app.active_reminder.is_none());

    // 2. 非提醒 AckRequired 展示期间新到提醒 r2 应入队不覆盖，待其关闭后再自动弹出 r2。
    app.world
        .say_with_kind("番茄钟结束", SpeechKind::AckRequired, now, 1000);
    app.execute(Effect::Speak {
        reason: Reason::Reminder { id: "r2".into() },
        text: "拉伸".into(),
        ms: 5000,
    })
    .unwrap();
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("番茄钟结束", SpeechKind::AckRequired))
    );
    assert_eq!(app.pending_reminders.len(), 1);
    app.feed(vec![Event::BubbleAck]).unwrap();
    assert_eq!(active_id(&app), Some("r2"));
    assert_eq!(
        app.world.speech_bubble(now),
        Some(("拉伸", SpeechKind::AckRequired))
    );

    if let Some(worker) = app.worker.as_mut() {
        assert!(worker.shutdown(Duration::from_secs(2)));
    }
    let saved = crate::reminders::load(&path).unwrap();
    assert_eq!(saved[0].to.as_deref(), Some("once:done"));
    let _ = std::fs::remove_dir_all(&dir);
}
