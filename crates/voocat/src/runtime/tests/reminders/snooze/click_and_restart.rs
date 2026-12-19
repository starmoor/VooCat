//! 稍后提醒写盘广播、跨重启不提前重弹与气泡按钮点击全链路回归测试。

use whisker_core::{
    behavior::SpeechKind,
    geom::Point,
    pose::Pose,
    rig::RigPose,
    time::{MonoMs, UnixMs},
};
use whisker_render::bubble::BubbleAction;

use super::super::*;
use super::wait_reload_broadcast;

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
