//! World 里的分段注视与输密码捂眼测试：节奏、外部目标接口、转身解耦、捂眼停手偷瞄与不叫醒睡猫。

use super::*;
use crate::apps::Category;
use crate::gaze::{CoverPhase, GazeTarget};

fn world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(1500, 752), Point::new(192, 288), work, 11);
    w.handle(Event::Layout {
        size: Point::new(192, 288),
        work,
        areas: vec![work],
        head_offset: Point::new(129, 165),
        scale: 1.0,
    });
    w
}

#[test]
fn segmented_gaze_tracks_multiple_targets_and_supports_external_target() {
    let mut w = world();
    w.set_gaze_mode(crate::gaze::GazeMode::Cursor);
    w.handle(Event::Focus {
        exe: "VS Code".into(),
        title: "main.rs".into(),
        category: Category::Work,
        pid: 1,
        rect: Some(Rect::new(100, 100, 900, 600)),
        now: UnixMs(0),
    });
    w.handle(Event::Cursor {
        pos: Point::new(1200, 700),
        on_body: false,
    });
    let (mut saw_cursor, mut saw_window, mut saw_ambient, mut saw_rest) =
        (false, false, false, false);
    for i in 0..1200u64 {
        let mono = i * 50;
        w.handle(Event::Tick { now: MonoMs(mono) });
        match w.gaze_target() {
            GazeTarget::Cursor => saw_cursor = true,
            GazeTarget::ActiveWindow => saw_window = true,
            GazeTarget::Ambient => saw_ambient = true,
            GazeTarget::Rest => saw_rest = true,
            GazeTarget::Action => {}
            GazeTarget::External(_) => unreachable!(),
        }
    }
    assert!(
        saw_cursor && saw_window && saw_ambient && saw_rest,
        "分段注视应覆盖光标、活动窗口、随机扫视与停顿"
    );

    // 外部注视目标（铭牌 / 另一只猫）接口生效且清除后恢复。
    let tag = Point::new(1850, 820);
    w.look_at(Some(tag));
    w.handle(Event::Tick {
        now: MonoMs(70_000),
    });
    assert_eq!(w.gaze_target(), GazeTarget::External(tag));
    w.look_at(None);
    w.handle(Event::Tick {
        now: MonoMs(75_000),
    });
    assert_ne!(w.gaze_target(), GazeTarget::External(tag));
}

#[test]
fn password_focus_covers_eyes_stays_silent_blocks_typing_and_peeks_on_blur() {
    let mut w = world();
    // 先让猫进入敲键盘并说一句话。
    w.handle(Event::Perform {
        behavior: Behavior::Type,
        now: MonoMs(100),
    });
    w.say("喵", MonoMs(100), 5000);
    w.handle(Event::Tick { now: MonoMs(100) });
    assert_eq!(w.behavior(), Behavior::Type);
    assert!(w.speech(MonoMs(100)).is_some());

    // 密码框聚焦：立刻停下当前活动、双爪捂眼、收起气泡保持安静、暂停注视。
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(100),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Covering);
    assert_eq!(w.behavior(), Behavior::Idle);
    assert!(w.speech(MonoMs(100)).is_none(), "捂眼时应保持安静");

    // 捂眼期间即使主人高频敲键盘，也不掏键盘、不推进注视。
    for i in 1..=200u64 {
        let mono = 100 + i * 50;
        w.handle(Event::Key);
        w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        w.handle(Event::Tick { now: MonoMs(mono) });
        assert_ne!(w.behavior(), Behavior::Type, "捂眼期间不该掏键盘");
        let p = w.pose(MonoMs(mono));
        assert_eq!(p.prop, crate::pose::Prop::None);
        assert_eq!((p.gaze_x, p.gaze_y), (0.0, 0.0));
        assert_eq!(p.eye_open, 0.0);
    }
    let covered = w.pose(MonoMs(10_100));
    assert_eq!(covered.cover_eyes, 1.0);
    assert_eq!(covered.cover_peek, 0.0);

    // 密码框失焦：先从爪缝偷瞄一眼，再放下爪子回到正常。
    w.handle(Event::PasswordFocus {
        focused: false,
        now: MonoMs(10_100),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Peeking);
    let peeking = w.pose(MonoMs(10_200));
    assert_eq!(peeking.eye_open, 1.0);
    assert_eq!(peeking.cover_peek, 1.0);
    assert!(peeking.cover_eyes > 0.5);

    w.handle(Event::Tick {
        now: MonoMs(11_100),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Lowering);

    w.handle(Event::Tick {
        now: MonoMs(11_500),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Off);
    let done = w.pose(MonoMs(11_500));
    assert_eq!(done.cover_eyes, 0.0);
    assert_eq!(done.cover_peek, 0.0);
}

#[test]
fn password_focus_does_not_wake_a_sleeping_cat() {
    let mut w = world();
    // 让猫累到回窝睡觉。
    w.handle(Event::Observe {
        now: UnixMs(0),
        mono: MonoMs(0),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    for _ in 0..8 {
        w.handle(Event::Action(crate::stats::Action::Play));
    }
    w.handle(Event::Action(crate::stats::Action::Eat));
    w.handle(Event::Action(crate::stats::Action::Drink));
    let mut mono = 100;
    for _ in 0..100 {
        w.handle(Event::Observe {
            now: UnixMs(mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        if w.behavior() == Behavior::Sleep {
            break;
        }
        mono += 100;
    }
    assert_eq!(w.behavior(), Behavior::Sleep);

    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(mono + 50),
    });
    assert_eq!(w.behavior(), Behavior::Sleep, "睡着的猫不能被密码框叫醒");
    assert_eq!(w.cover_phase(), CoverPhase::Off);
    assert_eq!(w.pose(MonoMs(mono + 100)).cover_eyes, 0.0);

    // 密码框仍聚焦期间，菜单照料也不得叫醒睡猫（B-P2-3）。
    w.handle(Event::Menu {
        item: 0,
        now: MonoMs(mono + 150),
    });
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.cover_phase(), CoverPhase::Off);
    // 若因其他路径醒来，下一拍立刻补上捂眼。
    w.wake_behavior(MonoMs(mono + 160));
    assert_ne!(w.behavior(), Behavior::Sleep);
    w.handle(Event::Tick {
        now: MonoMs(mono + 200),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Covering);
}
