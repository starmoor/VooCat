//! 运行时提醒开箱/退场/隐私门控、稍后提醒写盘广播、跨重启不提前重弹与气泡按钮点击全链路回归测试。

use std::{thread, time::Instant};

use whisker_core::{
    behavior::SpeechKind,
    effect::Effect,
    event::Event,
    geom::Point,
    mind::Reason,
    onboard::OnboardAct,
    pose::Pose,
    rig::RigPose,
    time::{MonoMs, UnixMs},
};
use whisker_llm::ChatOutcome;
use whisker_render::bubble::BubbleAction;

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

fn wait_reload_broadcast(a: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while a.take_reload_broadcasts() == 0 {
        a.poll_worker();
        assert!(Instant::now() < deadline, "等待后台写盘与广播超时");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn snooze_active_reminder_persists_broadcasts_and_defers_across_restart() {
    let dir = scratch_dir("snooze-core");
    let path = dir.join("reminders.json");
    let (mut inst, _rx) = app(monitors(), Point::new(0, 0), None);
    let t1 = inst.clock.unix();
    let offset = afternoon_offset(t1);
    let entry = crate::reminders::ReminderEntry::new_once(
        "r1".into(),
        "吃药".into(),
        t1.0,
        "15:00".into(),
        false,
    );
    crate::reminders::update(&path, |e| {
        e.push(entry);
        Ok(())
    })
    .unwrap();
    inst.reminders_path = path.clone();
    inst.reload_reminders().unwrap();
    focus_editor(&mut inst, t1);
    let m1 = inst.clock.mono();
    observe_at(&mut inst, t1, m1, offset);
    assert_eq!(active_id(&inst), Some("r1"));

    // 先等首次触发基线落盘完成，再测稍后 10 分钟（清常驻气泡、同步 Mind、写盘、重读并广播）。
    wait_reload_broadcast(&mut inst);
    let snooze_until = inst.clock.unix().0 + 600_000;
    assert!(inst.snooze_active_reminder(600_000));
    assert!(inst.active_reminder.is_none());
    assert!(inst.world.speech(m1).is_none());
    wait_reload_broadcast(&mut inst);
    let saved = crate::reminders::load(&path).unwrap();
    assert_eq!(saved[0].to.as_deref(), Some("once"));
    let until = saved[0].snooze_until_ms.expect("应落盘 snooze_until_ms");
    assert!(until >= snooze_until && until <= snooze_until + 5_000);

    // 同会话内：到期前不重弹，到期后重新弹出。
    let (mid, due) = (UnixMs(until - 60_000), UnixMs(until));
    observe_at(&mut inst, mid, MonoMs(m1.0 + 300_000), offset);
    assert!(inst.active_reminder.is_none());
    observe_at(&mut inst, due, MonoMs(m1.0 + 600_000), offset);
    assert_eq!(active_id(&inst), Some("r1"));

    // 跨重启：新实例加载盘上 snooze_until_ms，到期前不提前重弹，到期后再弹出。
    let (mut restarted, _rx2) = app(monitors(), Point::new(0, 0), None);
    restarted.reminders_path = path.clone();
    restarted.reload_reminders().unwrap();
    focus_editor(&mut restarted, mid);
    let m2 = restarted.clock.mono();
    observe_at(&mut restarted, mid, m2, offset);
    assert!(restarted.active_reminder.is_none());
    observe_at(&mut restarted, due, MonoMs(m2.0 + 300_000), offset);
    assert_eq!(active_id(&restarted), Some("r1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bubble_click_snooze_persists_advances_queue_and_ack_completes() {
    let Ok(font) = whisker_render::text::Font::load_system() else {
        return;
    };
    let dir = scratch_dir("snooze-click");
    let path = dir.join("reminders.json");
    let (mut inst, _rx) = app(monitors(), Point::new(0, 0), None);
    inst.font = Some(font);
    let t1 = inst.clock.unix();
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
            "伸展".into(),
            t1.0,
            "15:01".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();
    inst.reminders_path = path.clone();
    inst.reload_reminders().unwrap();

    // 非提醒 AckRequired 气泡不显示「稍后10分」次按钮。
    let rig = RigPose::from_pose(&Pose::default());
    let now = inst.clock.mono();
    inst.world
        .say_with_kind("番茄钟结束", SpeechKind::AckRequired, now, 1000);
    let pomo_scene = render_rig_scene(&inst, &rig).unwrap();
    assert_eq!(pomo_scene.bubble_actions.len(), 1);
    assert_eq!(pomo_scene.bubble_actions[0].action, BubbleAction::Ack);
    inst.world.dismiss_bubble();

    // 活跃提醒 r1 + 排队 r2：渲染出双按钮，点击 Snooze 命中区后 r1 稍后落盘且自动弹出 r2。
    assert!(inst.queue_or_show_reminder("r1".into(), "喝水".into(), 5000));
    assert!(!inst.queue_or_show_reminder("r2".into(), "伸展".into(), 5000));
    wait_reload_broadcast(&mut inst);
    let scene_r1 = render_rig_scene(&inst, &rig).unwrap();
    inst.bubble_actions = scene_r1.bubble_actions;
    let snooze_hit = inst
        .bubble_actions
        .iter()
        .find(|h| h.action == BubbleAction::Snooze)
        .expect("活跃提醒应渲染稍后10分按钮")
        .rect;
    let mut events = Vec::new();
    let sx = (snooze_hit.x + snooze_hit.w * 0.5).round() as i32;
    let sy = (snooze_hit.y + snooze_hit.h * 0.5).round() as i32;
    assert!(inst.try_ack_bubble_click(sx, sy, &mut events));
    assert!(events.is_empty(), "点击 Snooze 不应派发 BubbleAck");
    assert!(inst.bubble_actions.is_empty());
    assert_eq!(
        active_id(&inst),
        Some("r2"),
        "稍后 r1 后应自动弹出排队中的 r2"
    );
    wait_reload_broadcast(&mut inst);

    // 点击 r2 的 Ack 命中区仍走确认完成路径。
    let scene_r2 = render_rig_scene(&inst, &rig).unwrap();
    inst.bubble_actions = scene_r2.bubble_actions;
    let ack_hit = inst
        .bubble_actions
        .iter()
        .find(|h| h.action == BubbleAction::Ack)
        .expect("r2 应渲染知道了按钮")
        .rect;
    let ax = (ack_hit.x + ack_hit.w * 0.5).round() as i32;
    let ay = (ack_hit.y + ack_hit.h * 0.5).round() as i32;
    assert!(inst.try_ack_bubble_click(ax, ay, &mut events));
    assert_eq!(events.len(), 1);
    inst.feed(events).unwrap();
    assert!(inst.active_reminder.is_none());

    if let Some(worker) = inst.worker.as_mut() {
        assert!(worker.shutdown(Duration::from_secs(2)));
    }
    let saved = crate::reminders::load(&path).unwrap();
    let r1 = saved.iter().find(|e| e.id == "r1").unwrap();
    let r2 = saved.iter().find(|e| e.id == "r2").unwrap();
    assert_eq!(r1.to.as_deref(), Some("once"));
    assert!(r1.snooze_until_ms.is_some());
    assert_eq!(r2.to.as_deref(), Some("once:done"));
    let _ = std::fs::remove_dir_all(&dir);
}
