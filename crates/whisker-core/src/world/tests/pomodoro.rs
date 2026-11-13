//! 番茄钟陪伴模式在 `World` 中的低打扰静默、休息伸懒腰气泡、隐私/开箱保护与控制闭环单测。

use super::*;
use crate::behavior::SpeechKind;
use crate::onboard::OnboardAct;
use crate::pomodoro::{PomodoroCommand, PomodoroConfig, PomodoroPhase, PomodoroPreset};

fn test_world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(800, 752), Point::new(192, 288), work, 42);
    w.handle(Event::Layout {
        size: Point::new(192, 288),
        work,
        areas: vec![work],
        head_offset: Point::new(129, 165),
        scale: 1.0,
    });
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

#[test]
fn idle_pomodoro_has_zero_regression_and_not_in_snapshot() {
    let w = test_world();
    assert!(!w.is_pomodoro_quiet_focus());
    let snap = w.pomodoro_status(MonoMs(1_000));
    assert_eq!(snap.phase, PomodoroPhase::Idle);
    assert!(!snap.paused);
    assert_eq!(snap.cycle, 0);
    assert_eq!(snap.completed_cycles, 0);
    assert_eq!(snap.remaining_ms, 0);
    assert_eq!(snap.remaining_label, "00:00");
    assert!(!snap.quiet_focus);
}

#[test]
fn quiet_focus_suppresses_wandering_chatter_and_flavor_but_keeps_user_interactions() {
    let mut w = test_world();
    let start_pos = w.pos;
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(25, 5),
    )));
    assert!(w.is_pomodoro_quiet_focus());
    // 启动第 1 轮专注时不强弹气泡。
    assert_eq!(w.speech(MonoMs(1_000)), None);

    // 专注期间连续推进 Observe + Tick：不自主漫游、不发随机 Mind 搭话或 Flavor 台词。
    let mut mono = 1_000u64;
    for _ in 0..120 {
        mono += 250;
        let obs_fx = w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        let tick_fx = w.handle(Event::Tick { now: MonoMs(mono) });
        assert!(
            !obs_fx
                .iter()
                .chain(tick_fx.iter())
                .any(|e| matches!(e, Effect::Speak { .. })),
            "专注静默期间不应弹出随机搭话或 Flavor 台词"
        );
    }
    assert_eq!(w.pos, start_pos, "专注静默期间不应自主漫游挪动窗口");

    // 专注静默期间仍允许手动 say、拖动与隐私捂眼。
    w.say("手动测试", MonoMs(mono), 3_000);
    assert_eq!(w.speech(MonoMs(mono)), Some("手动测试"));
    let drag_fx = w.handle(Event::DragStart {
        pos: Point::new(850, 850),
    });
    assert!(
        drag_fx
            .iter()
            .any(|e| matches!(e, Effect::CaptureMouse { on: true }))
    );
    w.handle(Event::DragEnd);
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(mono + 50),
    });
    assert!(w.perception().password_focus);
}

#[test]
fn break_started_triggers_stretch_and_ack_bubble_then_next_focus_emits_passive() {
    let mut w = test_world();
    let cfg = PomodoroConfig::new(1, 1);
    w.handle(Event::Pomodoro(PomodoroCommand::Start(cfg)));
    assert!(w.is_pomodoro_quiet_focus());

    // 推进到 1 分钟到期触发 BreakStarted。
    let t_break = MonoMs(1_000 + 60_000);
    w.handle(Event::Tick { now: t_break });
    let status = w.pomodoro_status(t_break);
    assert_eq!(status.phase, PomodoroPhase::Break);
    assert_eq!(status.completed_cycles, 1);
    assert!(!status.quiet_focus);
    assert_eq!(w.behavior(), Behavior::Stretch);
    let bubble = w
        .speech_bubble(t_break)
        .expect("休息开始应弹出常驻提醒气泡");
    assert_eq!(bubble.1, SpeechKind::AckRequired);
    assert!(bubble.0.contains("伸个懒腰"), "{}", bubble.0);

    // 点击确认收起常驻气泡。
    let ack_fx = w.handle(Event::BubbleAck);
    assert_eq!(ack_fx, vec![Effect::Present]);
    assert_eq!(w.speech_bubble(t_break), None);

    // 休息 1 分钟到期切入第 2 轮专注，发短 Passive 气泡。
    let t_next = MonoMs(t_break.0 + 60_000);
    w.handle(Event::Tick { now: t_next });
    let status2 = w.pomodoro_status(t_next);
    assert_eq!(status2.phase, PomodoroPhase::Focus);
    assert_eq!(status2.cycle, 2);
    assert!(status2.quiet_focus);
    let focus_bubble = w
        .speech_bubble(t_next)
        .expect("第 2 轮专注开始应弹出简短 Passive 气泡");
    assert_eq!(focus_bubble.1, SpeechKind::Passive);
    assert!(focus_bubble.0.contains("专注"), "{}", focus_bubble.0);
}

#[test]
fn privacy_cover_and_onboarding_suppress_break_bubble_and_stretch() {
    // 密码框捂眼期间不弹休息气泡。
    let mut w = test_world();
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(1, 1),
    )));
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(2_000),
    });
    w.handle(Event::Tick {
        now: MonoMs(1_000 + 60_000),
    });
    assert_eq!(
        w.pomodoro_status(MonoMs(1_000 + 60_000)).phase,
        PomodoroPhase::Break
    );
    assert_eq!(w.speech_bubble(MonoMs(1_000 + 60_000)), None);

    // 开箱期间不弹休息气泡。
    let mut w_ob = test_world();
    w_ob.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(1, 1),
    )));
    w_ob.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(2_000),
    });
    w_ob.handle(Event::Tick {
        now: MonoMs(1_000 + 60_000),
    });
    assert_eq!(
        w_ob.pomodoro_status(MonoMs(1_000 + 60_000)).phase,
        PomodoroPhase::Break
    );
    // 开箱阶段若存在气泡，也不得是番茄钟的 AckRequired 提醒气泡。
    assert!(
        w_ob.speech_bubble(MonoMs(1_000 + 60_000))
            .is_none_or(|(_, kind)| kind != SpeechKind::AckRequired)
    );
}

#[test]
fn pause_resume_skip_stop_command_loop() {
    let mut w = test_world();
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroPreset::Deep.to_config(),
    )));
    assert_eq!(w.pomodoro_status(MonoMs(1_000)).remaining_label, "50:00");
    assert!(w.is_pomodoro_quiet_focus());

    // 暂停后解除 quiet_focus 并冻结剩余时长。
    w.handle(Event::Tick {
        now: MonoMs(1_000 + 10 * 60_000),
    });
    w.handle(Event::Pomodoro(PomodoroCommand::Pause));
    assert!(!w.is_pomodoro_quiet_focus());
    let paused = w.pomodoro_status(MonoMs(1_000 + 30 * 60_000));
    assert!(paused.paused);
    assert_eq!(paused.remaining_label, "40:00");

    // 恢复后重新进入 quiet_focus。
    w.handle(Event::Tick {
        now: MonoMs(1_000 + 30 * 60_000),
    });
    w.handle(Event::Pomodoro(PomodoroCommand::Resume));
    assert!(w.is_pomodoro_quiet_focus());
    assert!(!w.pomodoro_status(MonoMs(1_000 + 30 * 60_000)).paused);

    // 跳过专注直接进入休息，触发伸懒腰与 AckRequired 气泡。
    w.handle(Event::Pomodoro(PomodoroCommand::Skip));
    let skipped = w.pomodoro_status(MonoMs(1_000 + 30 * 60_000));
    assert_eq!(skipped.phase, PomodoroPhase::Break);
    assert_eq!(w.behavior(), Behavior::Stretch);
    assert!(
        w.speech_bubble(MonoMs(1_000 + 30 * 60_000))
            .is_some_and(|(_, kind)| kind == SpeechKind::AckRequired)
    );

    // 停止后静默回到 Idle，不强弹新气泡。
    w.dismiss_bubble();
    w.handle(Event::Pomodoro(PomodoroCommand::Stop));
    let stopped = w.pomodoro_status(MonoMs(1_000 + 30 * 60_000));
    assert_eq!(stopped.phase, PomodoroPhase::Idle);
    assert!(!stopped.quiet_focus);
    assert_eq!(w.speech_bubble(MonoMs(1_000 + 30 * 60_000)), None);
}
