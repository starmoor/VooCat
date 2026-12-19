//! 运行时信号消费、工具日志去重与整窗合成尺寸断言测试。

use super::super::*;

#[test]
fn a_round_takes_the_signals_the_mind_has_seen() {
    // 锁屏先进内核，心思要到同一拍的现状事件里才看到它。主循环在一拍喂完之后取走的只有这一段。
    let (mut app, rx, _script) = app_with_window(vec![UiEvent::Lifecycle(SessionEvent::Lock)]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert!(
        app.world.take_signals().is_empty(),
        "走完一拍，心思看过的信号已经取走，不越攒越多"
    );
    app.step(&rx, &mut last_tick).unwrap();
    assert!(app.world.take_signals().is_empty());
}

#[test]
fn a_failed_round_leaves_the_seen_signals_for_the_next_one() {
    let (mut app, rx, script) = app_with_window(vec![UiEvent::Lifecycle(SessionEvent::Lock)]);
    script.fail_present.set(true);
    let mut last_tick = None;
    assert!(app.step(&rx, &mut last_tick).is_err());
    // 出错那一拍在上屏时断掉，没走到取信号那一步。信号还在内核里：心思看过，等下一拍来取，没有丢。
    let left = app.world.take_signals();
    assert!(
        matches!(
            left.as_slice(),
            [
                whisker_core::perceive::Signal::PresenceChanged { .. },
                whisker_core::perceive::Signal::Session(_)
            ]
        ),
        "{left:?}"
    );
    // 恢复后的下一拍照常：解锁的信号被心思看到，由这一拍取走。
    script.fail_present.set(false);
    script
        .inbox
        .borrow_mut()
        .push_back(UiEvent::Lifecycle(SessionEvent::Unlock));
    app.step(&rx, &mut last_tick).unwrap();
    assert!(app.world.take_signals().is_empty());
}

#[test]
fn sim_tool_is_logged_like_any_other_tool_call() {
    use crate::runtime::control::{Control, handle};
    let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
    let log = std::env::temp_dir().join(format!("voocat-sim-tool-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let mut call = |name: &str| {
        handle(
            &mut app,
            Control::SimTool {
                name: name.into(),
                args: serde_json::Value::Null,
            },
        )
    };
    assert_eq!(call("stretch")["ok"], true);
    assert_eq!(call("nope")["ok"], false);
    // 调过的那一次与大模型调用记在同一个 target 下；不认识的那次什么都没调，不留。
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("\"target\":\"tool\"") && text.contains("sim-tool stretch"),
        "{text}"
    );
    assert_eq!(text.matches("sim-tool").count(), 1, "{text}");
    let _ = std::fs::remove_file(&log);
}

#[test]
fn speech_is_logged_once_per_change_and_again_when_repeated() {
    let log = std::env::temp_dir().join(format!("voocat-say-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let (mut app, _rx) = app(monitors(), Point::new(10, 20), None);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    let said = |log: &std::path::Path| {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .matches("\"target\":\"say\"")
            .count()
    };
    app.world.say("喵", app.clock.mono(), 60_000);
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 1);
    // 气泡还在的这几帧不重复记。
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 1);
    // 过期后再说同一句，要再记一次。截止时刻设成零，下一帧就已经过期。
    app.world.say("喵", MonoMs(0), 0);
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 1);
    app.world.say("喵", app.clock.mono(), 60_000);
    app.execute(whisker_core::effect::Effect::Present).unwrap();
    assert_eq!(said(&log), 2);
    // 行为没变就不重复记。
    let behaviors = std::fs::read_to_string(&log)
        .unwrap()
        .matches("\"target\":\"behavior\"")
        .count();
    assert_eq!(behaviors, 1);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn window_is_always_the_full_scene() {
    // 窗口一开就是整窗，说话不改尺寸，猫不会在开口时上下跳。
    let first = first_frame(&Look::orange(), 1.0).unwrap();
    assert_eq!((first.width, first.height), (192, 288));
    let (mut app, _rx) = app(monitors(), Point::new(10, 20), None);
    let pose = app.world.pose(app.clock.mono());
    let frame = render(&app, &pose).unwrap();
    assert_eq!((frame.width, frame.height), (192, 288));
    app.relayout().unwrap();
    assert_eq!(app.world.size, Point::new(192, 288));
    // 内核报的头部中心带着气泡区的 96，要正好落在画出来的头上，否则视线追的是错的点。
    let head = app.world.head_center();
    let local = Point::new(head.x - app.world.pos.x, head.y - app.world.pos.y);
    assert_eq!(local, Point::new(129, 96 + 69));
    assert!(frame.is_opaque_at(local.x, local.y));
    // 测试环境不一定有中文字体，有就再验说话这条路。
    let Ok(font) = Font::load_system() else {
        return;
    };
    app.font = Some(font);
    app.world.say("喵喵", app.clock.mono(), 60_000);
    app.frame = render(&app, &pose).unwrap();
    assert_eq!((app.frame.width, app.frame.height), (192, 288));
    // 气泡区有像素，命中测试认它，点着气泡也算点在猫身上。
    assert!(app.on_body(Point::new(10 + 129, 20 + 60)));
}
