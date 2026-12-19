//! 运行时主循环、拖拽、显示器重排与整窗合成的单元测试。

use super::*;

mod display;
mod signals_and_logging;

#[test]
fn the_fixture_keeps_local_time_out_of_the_minds_time_windows() {
    // 断言猫说了什么的测试都靠这一条：第一拍心思不按时间说话。它自己不跟真实钟点走，夹具改坏了在任何钟点都红。
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let secs = i64::from(app.local_now().0);
    let want = 15 * 3600 + 1800;
    assert!(
        (secs - want).abs() < 60,
        "本地时刻是 {}:{:02}，该在 15:30 附近",
        secs / 3600,
        secs % 3600 / 60
    );
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(
        app.world.speech(app.clock.mono()),
        None,
        "第一拍心思说了话，别的测试断言的气泡就被顶掉了"
    );
}

#[test]
fn drag_counts_only_moves_after_the_press_and_keeps_the_last() {
    let (mut app, rx, _script) = app_with_window(vec![
        // 按下之前的移动不算拖动。
        UiEvent::Cursor { x: 10, y: 10 },
        UiEvent::LeftDown { x: 100, y: 100 },
        UiEvent::Cursor { x: 130, y: 140 },
        // 一个批次里攒了几条，只取最后一条。
        UiEvent::Cursor { x: 160, y: 180 },
    ]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(60, 80));
}

#[test]
fn left_up_without_press_does_nothing() {
    let (mut app, rx, script) = app_with_window(vec![
        UiEvent::Cursor { x: 50, y: 50 },
        UiEvent::LeftUp { x: 50, y: 50 },
    ]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(0, 0));
    // 松开之后的移动也不会拖着窗口走。
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Cursor { x: 90, y: 90 });
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(0, 0));
}

#[test]
fn right_click_during_drag_never_opens_the_menu() {
    let (mut app, rx, script) = app_with_window(vec![
        UiEvent::LeftDown { x: 10, y: 10 },
        UiEvent::RightUp { x: 10, y: 10 },
        UiEvent::Cursor { x: 40, y: 30 },
        UiEvent::LeftUp { x: 40, y: 30 },
        UiEvent::RightUp { x: 40, y: 30 },
    ]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    // 拖动途中那次被吞掉，松手之后那次照常弹。
    assert_eq!(script.menus.get(), 1);
    // 拖动没有被打断，窗口跟到了最后的位置。
    assert_eq!(app.world.pos, Point::new(30, 20));
}

#[test]
fn hit_test_uses_the_position_after_the_drag() {
    // 头在整窗里的 (134, 96 + 66) 是实心的。
    let (mut app, rx, _script) = app_with_window(vec![
        UiEvent::LeftDown { x: 34, y: 162 },
        UiEvent::Cursor { x: 134, y: 262 },
        UiEvent::LeftUp { x: 134, y: 262 },
    ]);
    app.cursor_override = Some((Point::new(234, 262), MonoMs(u64::MAX)));
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.pos, Point::new(100, 100));
    // 光标压在挪动之后的头上，不该穿透。
    assert!(!app.world.click_through());
}

#[test]
fn tick_only_when_the_frame_is_due() {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.frames, 1);
    // 紧接着再跑一轮，比如被一条窗口消息叫醒：只轮询，不多画。
    // 调试构建渲染一帧可能超过 33ms，把 last_tick 对齐到当前时刻再测“帧间隔未到”。
    last_tick = Some(app.clock.mono());
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.frames, 1);
}

#[test]
fn a_stalled_loop_rearms_the_sensors_but_a_menu_does_not_count() {
    let (mut app, _rx, script) = app_with_window(vec![]);
    // 平常的一轮不算卡。
    app.rearm_after_stall(Duration::from_millis(20));
    assert_eq!(script.rearms.get(), 0);
    // 卡了 400 毫秒，钩子重装一遍。
    app.rearm_after_stall(Duration::from_millis(400));
    assert_eq!(script.rearms.get(), 1);
    // 菜单开着 500 毫秒不算卡：模态循环里消息照常派发，钩子照常被调。
    app.modal_time = Duration::from_millis(450);
    app.rearm_after_stall(Duration::from_millis(500));
    assert_eq!(script.rearms.get(), 1);
    // 菜单之外还卡了 300 毫秒，照重装。
    app.modal_time = Duration::from_millis(200);
    app.rearm_after_stall(Duration::from_millis(500));
    assert_eq!(script.rearms.get(), 2);
    assert_eq!(app.modal_time, Duration::from_millis(200));
}

#[test]
fn resuming_from_sleep_catches_the_stats_up() {
    let (mut app, rx, script) = app_with_window(vec![]);
    // 进程像是已经跑了半小时，零时刻睡下去，现在醒来。
    // 一拍的 dt 最多算五秒，不补的话睡着的这段时间猫不会饿。
    app.clock = Clock::new().aged(MonoMs(30 * 60_000));
    let before = app.world.needs().hunger;
    app.suspended_since = Some(MonoMs(0));
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Lifecycle(SessionEvent::Resume));
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    // 睡着时饥饿每小时涨 2.5，半小时该涨 1.25 上下。
    let gained = app.world.needs().hunger - before;
    assert!(
        gained > 0.8 && gained < 2.0,
        "{gained} {:?}",
        app.world.needs()
    );
    assert!(app.suspended_since.is_none());
    // 没睡过的唤醒不补算。
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Lifecycle(SessionEvent::Resume));
    let after = app.world.needs().hunger;
    app.step(&rx, &mut last_tick).unwrap();
    assert!(
        app.world.needs().hunger < after + 1.0,
        "{:?}",
        app.world.needs()
    );
}

#[test]
fn quit_stops_the_round_before_drawing_again() {
    let (mut app, rx, _script) = app_with_window(vec![UiEvent::Shutdown]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.exit_code, Some(0));
    assert_eq!(app.frames, 0);
}

#[test]
fn close_starts_depart_and_second_close_skips_immediately() {
    let (mut app, rx, _script) = app_with_window(vec![UiEvent::Close]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.exit_code, None);
    assert!(app.world.is_departing());

    app.world.handle(whisker_core::event::Event::RequestQuit {
        reason: "再次关闭".into(),
        now: app.clock.mono(),
    });
    assert!(app.world.is_done());
}
