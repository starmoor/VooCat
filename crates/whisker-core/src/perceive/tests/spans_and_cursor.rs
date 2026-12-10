//! 感知状态机：焦点段切分、连续工作计时与光标速度采样的单元测试。

use super::*;

#[test]
fn short_bounce_back_is_absorbed() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
    p.tick(MonoMs(0), UnixMs(30_000), 0, &mut out);
    // 待确认位此时应该已经有了 VS Code 这一段吗？还没有，它是当前时段。
    assert!(p.closed.is_empty());
    // 跳去微信一秒又跳回来。
    p.focus_changed(
        &app("微信", Category::Comms),
        "微信",
        UnixMs(30_000),
        &mut out,
    );
    p.focus_changed(
        &app("VS Code", Category::Work),
        "a.rs",
        UnixMs(31_000),
        &mut out,
    );
    assert!(p.closed.is_empty(), "一秒的来回不该单独成段");
    // 在 VS Code 里继续待够两秒，前面那整段就定稿。
    p.tick(MonoMs(0), UnixMs(33_500), 0, &mut out);
    let closed = p.take_closed_spans();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].app, "VS Code");
    // 跳去微信那一秒并进了 VS Code 这一段。
    assert_eq!(closed[0].end, UnixMs(31_000));
}

#[test]
fn long_switch_confirms_previous() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
    p.focus_changed(
        &app("微信", Category::Comms),
        "微信",
        UnixMs(600_000),
        &mut out,
    );
    p.tick(MonoMs(0), UnixMs(603_000), 0, &mut out);
    let closed = p.take_closed_spans();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].duration_ms(), 600_000);
    assert_eq!(closed[0].app, "VS Code");
}

#[test]
fn interrupt_flushes_everything() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
    p.tick(MonoMs(0), UnixMs(30_000), 0, &mut out);
    p.focus_changed(
        &app("Chrome", Category::Media),
        "视频",
        UnixMs(30_000),
        &mut out,
    );
    p.lifecycle(Lifecycle::Suspend, UnixMs(45_000), &mut out);
    let closed = p.take_closed_spans();
    assert_eq!(closed.len(), 2);
    assert_eq!(closed[1].duration_ms(), 15_000);
    assert!(p.focus.is_none());
}

#[test]
fn work_streak_announces_every_step() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
    let mut announced = Vec::new();
    // 每秒一拍走满 55 分钟。
    for second in 1..=3300u64 {
        p.tick(MonoMs(second * 1000), UnixMs(second * 1000), 0, &mut out);
        announced.extend(out.drain(..).filter_map(|s| match s {
            Signal::WorkStreak(m) => Some(m),
            _ => None,
        }));
    }
    assert_eq!(announced, vec![25, 50]);
}

#[test]
fn cursor_speed_smooths_and_decays() {
    let mut p = Perception::new();
    p.cursor_moved(Point::new(0, 0), MonoMs(0));
    p.cursor_moved(Point::new(100, 0), MonoMs(100));
    assert!(p.cursor_speed > 100.0);
    p.tick(MonoMs(100), UnixMs(0), 0, &mut Vec::new());
    // 一次瞬移不改变速度。
    p.cursor_moved(Point::new(5000, 5000), MonoMs(101));
    assert!(p.cursor_speed < 400.0);
}

/// 每 `step_ms` 报一次位置，速度 `px_per_s`，走两秒。
fn feed_moves(p: &mut Perception, step_ms: u64, px_per_s: u64) {
    p.cursor_moved(Point::new(0, 0), MonoMs(0));
    let samples = 2000 / step_ms;
    for i in 1..=samples {
        let ms = i * step_ms;
        p.cursor_moved(Point::new((ms * px_per_s / 1000) as i32, 0), MonoMs(ms));
    }
}

#[test]
fn cursor_speed_survives_a_high_polling_mouse() {
    // 同样每秒 600 像素。轮询率高的鼠标一毫秒就报一次，逐拍量全是舍入噪声；
    // 挨得近的采样攒够 8 毫秒再量，量出来的才与 8 毫秒一拍的一样。
    for step_ms in [1, 2, 4, 8] {
        let mut p = Perception::new();
        feed_moves(&mut p, step_ms, 600);
        assert!(
            (400.0..800.0).contains(&p.cursor_speed),
            "每 {step_ms} 毫秒一拍量出 {}",
            p.cursor_speed
        );
    }
}

#[test]
fn a_warp_inside_one_sample_is_not_speed() {
    let mut p = Perception::new();
    feed_moves(&mut p, 1, 1000);
    assert!(
        (800.0..1200.0).contains(&p.cursor_speed),
        "{}",
        p.cursor_speed
    );
    // 程序把光标挪到五千像素外，之后照常每毫秒一格。
    p.cursor_moved(Point::new(5000, 0), MonoMs(2001));
    for i in 2002..=2100u64 {
        p.cursor_moved(Point::new((5000 + i - 2001) as i32, 0), MonoMs(i));
    }
    // 瞬移只换基准，不并进下一段的速度里。
    assert!(p.cursor_speed < 2000.0, "{}", p.cursor_speed);
}

#[test]
fn cursor_speed_does_not_overflow_on_a_wide_virtual_screen() {
    let mut p = Perception::new();
    p.cursor_moved(Point::new(-30_000, -30_000), MonoMs(0));
    p.cursor_moved(Point::new(30_000, 30_000), MonoMs(1000));
    assert!(p.cursor_speed.is_finite() && p.cursor_speed > 0.0);
}

#[test]
fn a_backdated_boundary_never_ends_a_span_before_it_started() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    p.focus_changed(
        &app("VS Code", Category::Work),
        "a.rs",
        UnixMs(10_000_000),
        &mut out,
    );
    // 注入“90 分钟前锁的屏”，比这一段的起点还早。
    p.lifecycle(Lifecycle::Lock, UnixMs(10_000_000 - 90 * 60_000), &mut out);
    let closed = p.take_closed_spans();
    assert_eq!(closed.len(), 1);
    assert!(closed[0].end >= closed[0].start, "{:?}", closed[0]);
    assert_eq!(closed[0].duration_ms(), 0);
    // 并回前一段时终点只往后挪：回到前一件事的时刻比之前记的终点还早，不缩。
    let mut p = Perception::new();
    p.focus_changed(
        &app("VS Code", Category::Work),
        "a.rs",
        UnixMs(100_000),
        &mut out,
    );
    p.focus_changed(
        &app("微信", Category::Comms),
        "微信",
        UnixMs(600_000),
        &mut out,
    );
    p.focus_changed(
        &app("VS Code", Category::Work),
        "a.rs",
        UnixMs(500_000),
        &mut out,
    );
    p.interrupt(UnixMs(700_000));
    let closed = p.take_closed_spans();
    // 并进去的 B 段被丢掉，VS Code 那段留着，终点还停在 600_000；之后又起了一段新的 VS Code。
    assert_eq!(closed.len(), 2, "{closed:?}");
    assert_eq!(closed[0].end, UnixMs(600_000), "{:?}", closed[0]);
}

#[test]
fn work_break_resets_streak() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
    p.tick(MonoMs(1000), UnixMs(1000), 0, &mut out);
    p.tick(MonoMs(11_000), UnixMs(11_000), 0, &mut out);
    // 第一拍没有上一拍可比，记零；第二拍隔了十秒，单拍最多记五秒。
    assert_eq!(p.work_ms, 5_000);
    // 转去看视频，六分钟后工作累计清零。
    p.focus_changed(
        &app("Chrome", Category::Media),
        "视频",
        UnixMs(12_000),
        &mut out,
    );
    p.tick(MonoMs(372_000), UnixMs(372_000), 0, &mut out);
    assert_eq!(p.work_ms, 0);
}
