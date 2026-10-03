//! World 里与感知有关的测试：在场切换、离开回来、焦点时段、工作累计。

use super::*;
use crate::{apps::Category, perceive::Lifecycle, time::UnixMs};

struct Fixture;

impl Fixture {
    fn world() -> World {
        World::new(
            Point::new(100, 100),
            Point::new(192, 192),
            Rect::new(0, 0, 1920, 1040),
            1,
        )
    }

    fn focus(w: &mut World, exe: &str, category: Category, ms: u64) -> Vec<Effect> {
        w.handle(Event::Focus {
            exe: exe.into(),
            title: String::new(),
            category,
            pid: 1,
            rect: None,
            now: UnixMs(ms),
        })
    }

    fn observe(w: &mut World, ms: u64, idle_ms: u64) -> Vec<Effect> {
        w.handle(Event::Observe {
            now: UnixMs(ms),
            mono: MonoMs(ms),
            idle_ms,
            offset_secs: 8 * 3600,
        })
    }
}

#[test]
fn focus_spans_become_usage_effects() {
    let mut w = Fixture::world();
    Fixture::focus(&mut w, "VS Code", Category::Work, 0);
    Fixture::observe(&mut w, 603_000, 0);
    assert!(w.take_usage_nothing());
    Fixture::focus(&mut w, "Chrome", Category::Media, 600_000);
    let effects = Fixture::observe(&mut w, 606_000, 0);
    let spans: Vec<_> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::RecordUsage(span) => Some(span.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].app, "VS Code");
    assert_eq!(spans[0].duration_ms(), 600_000);
    assert_eq!(w.perception().focus.as_ref().unwrap().app, "Chrome");
}

#[test]
fn lock_and_unlock_produce_signals() {
    let mut w = Fixture::world();
    w.handle(Event::Lifecycle {
        what: Lifecycle::Lock,
        now: UnixMs(1_000),
    });
    assert_eq!(w.perception().presence, crate::perceive::Presence::Locked);
    // 信号先留给心思，下一拍现状事件它看过之后运行时才取得到。
    assert!(w.take_signals().is_empty(), "心思还没看过，不交给运行时");
    Fixture::observe(&mut w, 1_083, 0);
    let signals = w.take_signals();
    assert!(
        signals
            .iter()
            .any(|s| matches!(s, Signal::Session(Lifecycle::Lock)))
    );
    assert!(w.take_signals().is_empty(), "信号取走就不重复");
}

#[test]
fn input_pulse_fades_over_time() {
    let mut w = Fixture::world();
    w.handle(Event::Key);
    assert!(w.perception().activity > 0.0);
    // 真实节拍约 83 毫秒一次，走满三分钟后活跃度基本忘光。
    for i in 1..=2200u64 {
        Fixture::observe(&mut w, i * 83, 0);
    }
    assert!(
        w.perception().activity < 1e-6,
        "{:?}",
        w.perception().activity
    );
}

#[test]
fn mouse_move_updates_cursor_speed() {
    let mut w = Fixture::world();
    w.handle(Event::Mouse {
        pos: Point::new(0, 0),
        kind: MouseKind::Move,
        now: MonoMs(0),
    });
    w.handle(Event::Mouse {
        pos: Point::new(100, 0),
        kind: MouseKind::Move,
        now: MonoMs(100),
    });
    assert!(w.perception().cursor_speed > 100.0);
    assert_eq!(w.perception().cursor, Some(Point::new(100, 0)));
}

#[test]
fn quit_flushes_the_span_in_progress() {
    let mut w = Fixture::world();
    Fixture::focus(&mut w, "VS Code", Category::Work, 0);
    Fixture::observe(&mut w, 600_000, 0);
    let effects = w.handle(Event::Quit {
        reason: "test".into(),
    });
    assert!(
        effects.iter().any(|e| matches!(e,
            Effect::RecordUsage(span) if span.app == "VS Code" && span.duration_ms() == 600_000
        )),
        "{effects:?}"
    );
    assert!(matches!(effects.last(), Some(Effect::Quit { code: 0 })));
}

impl World {
    fn take_usage_nothing(&self) -> bool {
        self.perception().closed_is_empty()
    }
}
