//! 番茄钟陪伴模式状态机单元测试：覆盖 25/5、50/10 循环、暂停恢复、跳过停止、边界钳制与时钟回退。

use super::*;

fn mins(m: u64) -> u64 {
    m * MS_PER_MINUTE
}

#[test]
fn classic_25_5_full_cycle_and_next_round() {
    let mut p = Pomodoro::new();
    assert_eq!(p.phase(), PomodoroPhase::Idle);
    assert!(!p.is_quiet_focus());

    let t0 = MonoMs(1_000);
    assert_eq!(
        p.start(PomodoroPreset::Classic, t0),
        PomodoroEvent::FocusStarted { cycle: 1 }
    );
    assert_eq!(p.phase(), PomodoroPhase::Focus);
    assert!(p.is_quiet_focus());
    assert_eq!(p.remaining_ms(t0), mins(25));
    assert_eq!(p.remaining_label(t0), "25:00");

    // 专注未到期不触发事件。
    let t_mid = MonoMs(t0.0 + mins(24) + 59_000);
    assert_eq!(p.tick(t_mid), None);
    assert_eq!(p.remaining_label(t_mid), "00:01");

    // 专注满 25 分钟进入第 1 轮休息，completed_cycles 记 1。
    let t_break = MonoMs(t0.0 + mins(25));
    assert_eq!(
        p.tick(t_break),
        Some(PomodoroEvent::BreakStarted { cycle: 1 })
    );
    assert_eq!(p.phase(), PomodoroPhase::Break);
    assert!(!p.is_quiet_focus());
    assert_eq!(p.completed_cycles(), 1);
    assert_eq!(p.remaining_label(t_break), "05:00");

    // 休息满 5 分钟自动进入第 2 轮专注。
    let t_next = MonoMs(t_break.0 + mins(5));
    assert_eq!(
        p.tick(t_next),
        Some(PomodoroEvent::FocusStarted { cycle: 2 })
    );
    assert_eq!(p.phase(), PomodoroPhase::Focus);
    assert_eq!(p.cycle(), 2);
    assert_eq!(p.completed_cycles(), 1);
    assert!(p.is_quiet_focus());
}

#[test]
fn deep_50_10_full_cycle() {
    let mut p = Pomodoro::new();
    let t0 = MonoMs(0);
    assert_eq!(
        p.start(PomodoroPreset::Deep, t0),
        PomodoroEvent::FocusStarted { cycle: 1 }
    );
    assert_eq!(p.remaining_label(t0), "50:00");

    let t_break = MonoMs(mins(50));
    assert_eq!(
        p.tick(t_break),
        Some(PomodoroEvent::BreakStarted { cycle: 1 })
    );
    assert_eq!(p.remaining_label(t_break), "10:00");

    let t_next = MonoMs(mins(60));
    assert_eq!(
        p.tick(t_next),
        Some(PomodoroEvent::FocusStarted { cycle: 2 })
    );
    assert_eq!(p.completed_cycles(), 1);
}

#[test]
fn pause_and_resume_preserve_remaining_time_and_quiet_flag() {
    let mut p = Pomodoro::new();
    assert!(!p.pause(MonoMs(0)));
    assert!(!p.resume(MonoMs(0)));

    p.start(PomodoroPreset::Classic, MonoMs(10_000));
    // 跑了 10 分钟后暂停，还剩 15 分钟。
    let t_pause = MonoMs(10_000 + mins(10));
    assert!(p.pause(t_pause));
    assert!(!p.pause(t_pause));
    assert!(p.is_paused());
    assert!(!p.is_quiet_focus());

    // 暂停期间无论过多久都不推进、不掉剩余时间。
    let t_wait = MonoMs(t_pause.0 + mins(99));
    assert_eq!(p.tick(t_wait), None);
    assert_eq!(p.remaining_ms(t_wait), mins(15));
    assert_eq!(p.remaining_label(t_wait), "15:00");

    // 恢复后继续扣减剩余 15 分钟。
    assert!(p.resume(t_wait));
    assert!(!p.resume(t_wait));
    assert!(p.is_quiet_focus());
    assert_eq!(p.remaining_ms(MonoMs(t_wait.0 + mins(5))), mins(10));
    assert_eq!(
        p.tick(MonoMs(t_wait.0 + mins(15))),
        Some(PomodoroEvent::BreakStarted { cycle: 1 })
    );
}

#[test]
fn skip_advances_phase_and_stop_clears_state() {
    let mut p = Pomodoro::new();
    assert_eq!(p.skip(MonoMs(0)), None);
    assert_eq!(p.stop(), None);

    p.start(PomodoroPreset::Classic, MonoMs(0));
    assert_eq!(
        p.skip(MonoMs(mins(3))),
        Some(PomodoroEvent::BreakStarted { cycle: 1 })
    );
    assert_eq!(p.phase(), PomodoroPhase::Break);
    assert_eq!(p.completed_cycles(), 0);
    assert_eq!(p.remaining_ms(MonoMs(mins(3))), mins(5));

    assert_eq!(
        p.skip(MonoMs(mins(4))),
        Some(PomodoroEvent::FocusStarted { cycle: 2 })
    );
    assert_eq!(p.phase(), PomodoroPhase::Focus);
    assert_eq!(p.cycle(), 2);

    assert_eq!(p.stop(), Some(PomodoroEvent::Stopped));
    assert_eq!(p.stop(), None);
    let snap = p.status(MonoMs(mins(5)));
    assert_eq!(snap.phase, PomodoroPhase::Idle);
    assert!(!snap.paused);
    assert_eq!(snap.cycle, 0);
    assert_eq!(snap.completed_cycles, 0);
    assert_eq!(snap.remaining_ms, 0);
    assert_eq!(snap.remaining_label, "00:00");
    assert!(!snap.quiet_focus);
}

#[test]
fn custom_minutes_are_clamped_safely() {
    let low = PomodoroConfig::from_preset(PomodoroPreset::Custom {
        focus_mins: 0,
        break_mins: 0,
    });
    assert_eq!(low.focus_mins, MIN_MINUTES);
    assert_eq!(low.break_mins, MIN_MINUTES);

    let high = PomodoroConfig::from_preset(PomodoroPreset::Custom {
        focus_mins: 999,
        break_mins: 500,
    });
    assert_eq!(high.focus_mins, MAX_MINUTES);
    assert_eq!(high.break_mins, MAX_MINUTES);

    // 即使手动构造非法结构体字段，start 也会二次钳制。
    let mut p = Pomodoro::new();
    p.start(
        PomodoroConfig {
            focus_mins: 0,
            break_mins: 999,
        },
        MonoMs(0),
    );
    assert_eq!(p.config().focus_mins, MIN_MINUTES);
    assert_eq!(p.config().break_mins, MAX_MINUTES);
    assert_eq!(p.remaining_label(MonoMs(0)), "01:00");
}

#[test]
fn clock_regression_and_huge_jump_stay_safe() {
    let mut p = Pomodoro::new();
    p.start(PomodoroPreset::Classic, MonoMs(100_000));

    // 时间倒退不崩溃，不触发切换，剩余时间不超上限。
    assert_eq!(p.tick(MonoMs(50_000)), None);
    assert_eq!(p.remaining_ms(MonoMs(50_000)), mins(25));

    // 巨大步长（如系统休眠数小时）单次 tick 只切入下一阶段、保留 completed_cycles，不死循环。
    let huge = MonoMs(100_000 + mins(600));
    assert_eq!(p.tick(huge), Some(PomodoroEvent::BreakStarted { cycle: 1 }));
    assert_eq!(p.phase(), PomodoroPhase::Break);
    assert_eq!(p.completed_cycles(), 1);
    assert_eq!(p.remaining_ms(huge), mins(5));
}

#[test]
fn remaining_label_formatting_boundaries() {
    assert_eq!(format_mm_ss(0), "00:00");
    assert_eq!(format_mm_ss(1), "00:01");
    assert_eq!(format_mm_ss(999), "00:01");
    assert_eq!(format_mm_ss(1_000), "00:01");
    assert_eq!(format_mm_ss(59_001), "01:00");
    assert_eq!(format_mm_ss(mins(180)), "180:00");
}
