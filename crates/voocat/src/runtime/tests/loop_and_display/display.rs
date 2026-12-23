//! 多显示器布局、显示变更、远程连入重排与位置恢复单元测试。

use super::*;

#[test]
fn starting_monitor_follows_the_window_not_the_list_order() {
    // 副屏排在主屏前面。
    let monitors = vec![
        Monitor {
            bounds: Rect::new(1920, 0, 2560, 1440),
            work: Rect::new(1920, 0, 2560, 1400),
            primary: false,
        },
        Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        },
    ];
    let size = Point::new(192, 288);
    assert_eq!(monitor_of(&monitors, Point::new(1704, 724), size), 1);
    assert_eq!(monitor_of(&monitors, Point::new(3000, 100), size), 0);
    // 下标对了，布局之后窗口留在原地；写死 0 会被夹到副屏左缘。
    let (mut app, _rx) = app(monitors, Point::new(1704, 724), None);
    app.monitor = 1;
    app.relayout().unwrap();
    assert_eq!(app.world.pos, Point::new(1704, 724));
    // 可活动范围是所有屏幕工作区的并集，窗口跨在两块屏之间也不会被夹走。
    app.monitor = 0;
    app.relayout().unwrap();
    assert_eq!(app.world.pos, Point::new(1704, 724));
}

#[test]
fn relayout_hands_every_monitor_to_the_kernel() {
    // 主屏 1920×1040 在左，副屏 2560×1400 在右。两块屏都要交给内核，
    // 地面线按窗口所在的那块算，否则猫在矮屏上游走会走到屏幕下面。
    let monitors = vec![
        Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        },
        Monitor {
            bounds: Rect::new(1920, 0, 2560, 1440),
            work: Rect::new(1920, 0, 2560, 1400),
            primary: false,
        },
    ];
    let (mut app, _rx) = app(monitors, Point::new(100, 100), None);
    app.relayout().unwrap();
    assert_eq!(
        app.world.areas(),
        [Rect::new(0, 0, 1920, 1040), Rect::new(1920, 0, 2560, 1400)]
    );
    assert_eq!(app.world.area(), Rect::new(0, 0, 1920, 1040));
    assert_eq!(app.world.work(), Rect::new(0, 0, 4480, 1400));
}

#[test]
fn display_change_relayouts_with_a_fresh_monitor_list() {
    // 启动时只有一块小屏，窗口贴在它的右下角。
    let small = vec![Monitor {
        bounds: Rect::new(0, 0, 800, 600),
        work: Rect::new(0, 0, 800, 560),
        primary: true,
    }];
    let (mut app, rx) = app(small, Point::new(608, 272), None);
    assert_eq!(app.world.work(), Rect::new(0, 0, 800, 560));
    // headless 平台报的是 1920×1080。既没换屏也没换 DPI，但显示器确实变了，得按新列表重新布局。
    app.relayout_requested = true;
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.work(), Rect::new(0, 0, 1920, 1040));
}

#[test]
fn remote_connect_triggers_fresh_monitor_relayout() {
    // 模拟在低分辨率/未稳定会话里启动后，RDP 远程连入切换为 1920×1080。
    let small = vec![Monitor {
        bounds: Rect::new(0, 0, 960, 540),
        work: Rect::new(0, 0, 960, 520),
        primary: true,
    }];
    let script = Rc::new(Script {
        inbox: RefCell::new(vec![UiEvent::Lifecycle(SessionEvent::RemoteConnect)].into()),
        ..Script::default()
    });
    let (mut app, rx) = app(
        small,
        Point::new(100, 100),
        Some(Box::new(FakeSurface(script))),
    );
    assert_eq!(app.world.work(), Rect::new(0, 0, 960, 520));
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.work(), Rect::new(0, 0, 1920, 1040));
}

#[test]
fn restored_position_reaches_the_window_and_cli_pos_wins() {
    // 副屏排在主屏前面，存档位置落在副屏上。
    let monitors = vec![
        Monitor {
            bounds: Rect::new(1920, 0, 2560, 1440),
            work: Rect::new(1920, 0, 2560, 1400),
            primary: false,
        },
        Monitor {
            bounds: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1040),
            primary: true,
        },
    ];
    let script = Rc::new(Script::default());
    let (mut app, _rx) = app(
        monitors.clone(),
        Point::new(3000, 100),
        Some(Box::new(FakeSurface(script.clone()))),
    );
    app.relayout().unwrap();
    // 建内核时只拿到主屏的工作区，副屏上的位置先被夹到主屏右缘。
    assert_eq!(app.world.pos, Point::new(1728, 100));
    assert_eq!(
        *script.moves.borrow().last().unwrap(),
        Point::new(1728, 100)
    );
    let saved = crate::profile::Profile {
        version: crate::profile::VERSION,
        saved_at: 0,
        pos: (3000, 100),
        nest: (3000, 100),
        needs: [50.0; 5],
        health: 85.0,
        muscle: 35.0,
        personality: None,
        boldness: None,
        age_months: None,
        breed: None,
        sex: None,
        metabolic_state: None,
        taste_profile: None,
        trust: None,
        peak_trust: None,
        play_habits: None,
        owner_peak_hour_offset: None,
        water_mark: None,
        morning_done: None,
        memory: Vec::new(),
    };
    app.load_saved(Some(&saved), None).unwrap();
    assert_eq!(app.world.pos, Point::new(3000, 100));
    // 窗口要跟上内核。只改内核不改窗口，命中测试与穿透都按一个看不见的矩形算。
    assert_eq!(
        *script.moves.borrow().last().unwrap(),
        Point::new(3000, 100)
    );
    // 命令行给了位置就压过存档，与开窗时的优先级一致。
    app.load_saved(Some(&saved), Some((100, 200))).unwrap();
    assert_eq!(app.world.pos, Point::new(100, 200));
    assert_eq!(*script.moves.borrow().last().unwrap(), Point::new(100, 200));
    // 显示器拔了，存档位置落在所有屏幕之外：夹回工作区，窗口跟着挪到夹过的位置。
    app.monitors = monitors[1..].to_vec();
    app.load_saved(Some(&saved), None).unwrap();
    assert_eq!(app.world.pos, Point::new(1728, 100));
    assert_eq!(
        *script.moves.borrow().last().unwrap(),
        Point::new(1728, 100)
    );
}
