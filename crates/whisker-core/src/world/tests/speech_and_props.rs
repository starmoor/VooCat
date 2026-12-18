//! `World` 头部基准联动、气泡截断、舞台道具生命周期与踩奶行为单元测试。

use super::*;

#[test]
fn head_center_follows_body_mode() {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(900, 752), Point::new(192, 288), work, 1);
    w.handle(Event::Layout {
        size: Point::new(192, 288),
        work,
        areas: vec![work],
        head_offset: Point::new(129, 165),
        scale: 1.0,
    });
    // 15:00 CST，避开 05:00–11:00 早安问候窗触发的伴随打哈欠。
    let base_ms = 7 * 3_600_000;
    w.handle(Event::Observe {
        now: UnixMs(base_ms),
        mono: MonoMs(0),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    let standing = w.head_center();
    assert_eq!(standing, Point::new(900 + 129, 752 + 165));
    // 趴下之后头往右下挪，与画出来的头一致。
    for i in 1..=40u64 {
        for _ in 0..3 {
            let _ = w.handle(Event::Action(crate::stats::Action::Play));
        }
        let _ = w.handle(Event::Observe {
            now: UnixMs(base_ms + i * 1000),
            mono: MonoMs(i * 1000),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
    }
    assert_eq!(w.behavior(), Behavior::Sleep, "{:?}", w.needs());
    let lying = w.head_center();
    assert_eq!(
        lying.x - standing.x,
        (crate::pose::HEAD_CENTER_LIE.0 - crate::pose::HEAD_CENTER.0) as i32
    );
    assert_eq!(lying.y - standing.y, 88 - 69);
}

#[test]
fn long_speech_is_cut_with_an_ellipsis() {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(0, 752), Point::new(192, 288), work, 1);
    w.say("喵".repeat(80), MonoMs(0), 1000);
    let speech = w.speech(MonoMs(1)).unwrap().to_string();
    assert_eq!(speech.chars().count(), 48);
    assert!(speech.ends_with('…'));
    w.say("短话".to_string(), MonoMs(0), 1000);
    assert_eq!(w.speech(MonoMs(1)), Some("短话"));
}

#[test]
fn cutting_counts_characters_not_bytes() {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(0, 752), Point::new(192, 288), work, 1);
    // 正好 48 个字一个不多，原样保留。
    let exact: String = "喵".repeat(48);
    w.say(exact.clone(), MonoMs(0), 1000);
    assert_eq!(w.speech(MonoMs(1)), Some(exact.as_str()));
    // 第 49 个字才截：留 47 个字加省略号。按字数算，三个字节的中文也只算一个。
    let cut = format!("{}…", "喵".repeat(47));
    w.say("喵".repeat(49), MonoMs(0), 1000);
    assert_eq!(w.speech(MonoMs(1)), Some(cut.as_str()));
    w.say("喵".repeat(50), MonoMs(0), 1000);
    assert_eq!(w.speech(MonoMs(1)), Some(cut.as_str()));
}

#[test]
fn stage_prop_enters_and_auto_exits_on_drag_interrupt() {
    use crate::stage_prop::{PropKind, PropPhase};
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), work, 7);
    w.handle(Event::Tick { now: MonoMs(0) });
    assert_eq!(w.stage_prop(), None);

    w.handle(Event::Perform {
        behavior: Behavior::Type,
        now: MonoMs(16),
    });
    w.handle(Event::Tick { now: MonoMs(32) });
    let entering = w.stage_prop().expect("敲键盘应启动桌面键盘入场");
    assert_eq!(entering.kind, PropKind::DeskKeyboard);
    assert!(matches!(entering.phase, PropPhase::Entering(_)));

    // 推进超过入场时长后进入稳态
    for step in 1..=16 {
        w.handle(Event::Tick {
            now: MonoMs(32 + step * 16),
        });
    }
    assert!(matches!(
        w.stage_prop().map(|p| p.phase),
        Some(PropPhase::Active(_))
    ));

    // 拖拽打断后立即转入退场，并在若干拍后完全清空
    w.handle(Event::DragStart {
        pos: Point::new(596, 860),
    });
    assert!(matches!(
        w.stage_prop().map(|p| p.phase),
        Some(PropPhase::Exiting(_))
    ));
    for step in 1..=16 {
        w.handle(Event::Tick {
            now: MonoMs(288 + step * 16),
        });
    }
    assert_eq!(w.stage_prop(), None);
}

#[test]
fn knead_behavior_uses_blanket_prop_and_squinted_eyes() {
    use crate::pose::{BodyMode, Prop};
    use crate::stage_prop::{PropKind, PropPhase};
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), work, 11);
    w.handle(Event::Tick { now: MonoMs(0) });
    w.handle(Event::Perform {
        behavior: Behavior::Knead,
        now: MonoMs(16),
    });
    assert_eq!(w.behavior(), Behavior::Knead);
    for step in 1..=20 {
        w.handle(Event::Tick {
            now: MonoMs(16 + step * 16),
        });
    }
    let pose = w.pose(MonoMs(336));
    assert_eq!(pose.mode, BodyMode::Sit);
    assert_eq!(pose.prop, Prop::Blanket);
    assert!(pose.eye_open < 0.35, "踩奶应满足眯眼：{}", pose.eye_open);
    let sp = w.stage_prop().expect("踩奶应展开软垫道具");
    assert_eq!(sp.kind, PropKind::Blanket);
    assert!(matches!(sp.phase, PropPhase::Active(_)));
}
