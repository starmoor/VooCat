//! 运行时短按轻戳、连续狂点烦躁与拖拽阈值分离的回归测试。

use std::sync::atomic::AtomicUsize;

use whisker_core::{behavior::Behavior, effect::Effect, onboard::OnboardAct, sound::SoundCue};
use whisker_platform::{
    info::{ForegroundInfo, MemoryInfo, RawWindow, SessionInfo},
    platform::{ControlListener, Platform},
};

use super::*;

struct ChatCount(AtomicUsize);

macro_rules! fwd {
    ($(fn $n:ident(&self $(, $a:ident: $t:ty)*) -> $r:ty;)*) => {
        $(fn $n(&self $(, $a: $t)*) -> $r { HeadlessPlatform.$n($($a),*) })*
    };
}

impl Platform for ChatCount {
    fn name(&self) -> &'static str {
        "chat-count"
    }
    fwd! {
        fn monitors(&self) -> io::Result<Vec<Monitor>>;
        fn cursor_pos(&self) -> io::Result<Point>;
        fn session(&self) -> io::Result<SessionInfo>;
        fn memory(&self) -> io::Result<MemoryInfo>;
        fn open_surface(&self, p: Point, s: Point) -> io::Result<Box<dyn Surface>>;
        fn open_control(&self, id: &str) -> io::Result<Box<dyn ControlListener>>;
        fn control_request(&self, id: &str, l: &str) -> io::Result<String>;
        fn local_offset_secs(&self, u: whisker_core::time::UnixMs) -> i32;
        fn capture_region(&self, r: Rect) -> io::Result<Frame>;
        fn left_button_down(&self) -> io::Result<bool>;
        fn foreground(&self) -> io::Result<Option<ForegroundInfo>>;
        fn focused_is_password(&self) -> io::Result<bool>;
        fn visible_windows(&self) -> io::Result<Vec<RawWindow>>;
        fn last_input_ms(&self) -> io::Result<u64>;
        fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs>;
        fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>>;
    }
    fn open_chat_input(&self, _: Point, _: &str) -> io::Result<()> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

fn push(script: &Script, evs: impl IntoIterator<Item = UiEvent>) {
    script.inbox.borrow_mut().extend(evs);
}

fn click_at(app: &mut App, script: &Script, ms: u64, (dx, dy): (i32, i32)) -> Vec<Event> {
    app.clock = Clock::new().aged(MonoMs(ms));
    let (x, y) = (40 + dx, 40 + dy);
    push(script, [UiEvent::LeftDown { x: 40, y: 40 }]);
    if (dx, dy) != (0, 0) {
        push(script, [UiEvent::Cursor { x, y }]);
    }
    push(script, [UiEvent::LeftUp { x, y }]);
    app.collect_ui()
}

fn is_poke(evs: &[Event], want: bool) -> bool {
    matches!(evs, [Event::Poke { annoyed, .. }] if *annoyed == want)
}

fn has_sound(fx: &[Effect], want: SoundCue) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::PlaySound { cue, .. } if *cue == want))
}

#[test]
fn short_click_and_small_jitter_poke_without_entering_held() {
    let (mut app, _rx, script) = app_with_window(vec![]);
    let evs = click_at(&mut app, &script, 1_000, (0, 0));
    assert!(is_poke(&evs, false));
    let h0 = app.world.needs().happiness;
    let fx: Vec<_> = evs.into_iter().flat_map(|e| app.world.handle(e)).collect();
    assert_ne!(app.world.behavior(), Behavior::Held);
    assert!(app.world.needs().happiness > h0 && has_sound(&fx, SoundCue::Purr));
    assert_eq!(app.world.pos, Point::new(0, 0));

    // 小于 6px 抖动同样视作短按，不触发拖拽。
    assert!(is_poke(&click_at(&mut app, &script, 1_200, (4, -3)), false));
    assert!(!app.drag_active && app.drag_anchor.is_none());
}

#[test]
fn drag_past_threshold_moves_window_without_poking() {
    let (mut app, _rx, script) = app_with_window(vec![
        UiEvent::LeftDown { x: 40, y: 40 },
        UiEvent::Cursor { x: 60, y: 40 },
    ]);
    let h0 = app.world.needs().happiness;
    let evs = app.collect_ui();
    assert!(matches!(
        evs.as_slice(),
        [Event::DragStart { .. }, Event::DragDelta { dx: 20, dy: 0 }]
    ));
    assert!(app.drag_active);
    app.feed(evs).unwrap();
    assert!(app.world.behavior() == Behavior::Held && app.world.pos == Point::new(20, 0));

    // CaptureMouse { on: false } 同步清零 drag_anchor 与 drag_active。
    app.execute(Effect::CaptureMouse { on: false }).unwrap();
    assert!(!app.drag_active && app.drag_anchor.is_none());

    app.drag_anchor = Some((40, 40));
    app.drag_active = true;
    push(&script, [UiEvent::LeftUp { x: 60, y: 40 }]);
    let evs = app.collect_ui();
    assert_eq!(evs, vec![Event::DragEnd]);
    app.feed(evs).unwrap();
    assert!(!app.drag_active && app.drag_anchor.is_none());
    assert!(app.world.needs().happiness == h0 && app.world.affect().anger == 0.0);
}

#[test]
fn rapid_clicks_annoy_on_third_and_reset_after_window() {
    let (mut app, _rx, script) = app_with_window(vec![]);
    let e1 = click_at(&mut app, &script, 1_000, (0, 0));
    let e2 = click_at(&mut app, &script, 1_200, (0, 0));
    let e3 = click_at(&mut app, &script, 1_500, (0, 0));
    assert!(is_poke(&e1, false) && is_poke(&e2, false) && is_poke(&e3, true));

    app.feed(e1).unwrap();
    app.feed(e2).unwrap();
    let (h0, a0) = (app.world.needs().happiness, app.world.affect().anger);
    let fx: Vec<_> = e3.into_iter().flat_map(|e| app.world.handle(e)).collect();
    assert!(app.world.affect().anger > a0 && has_sound(&fx, SoundCue::Chirp));
    assert_eq!(app.world.needs().happiness, h0);

    // 超过 1800ms 窗口后恢复温和摸头；时钟倒退也同步清理旧记录。
    assert!(is_poke(&click_at(&mut app, &script, 4_500, (0, 0)), false));
    assert!(is_poke(&click_at(&mut app, &script, 500, (0, 0)), false));
}

#[test]
fn double_click_right_click_onboarding_and_gates_preserved() {
    let plat = Arc::new(ChatCount(AtomicUsize::new(0)));
    let (mut app, rx, script) = app_with_window(vec![]);
    app.platform = plat.clone();
    let (bx, by) = (0..app.frame.height as i32)
        .flat_map(|y| (0..app.frame.width as i32).map(move |x| (x, y)))
        .find(|&(x, y)| app.on_body(Point::new(x, y)))
        .unwrap();

    // 首次点击松手后双击照常打开快捷聊天，尾部 LeftUp 不产生额外事件。
    let _ = click_at(&mut app, &script, 1_000, (0, 0));
    let (dbl, up) = (
        UiEvent::LeftDoubleClick { x: bx, y: by },
        UiEvent::LeftUp { x: bx, y: by },
    );
    push(&script, [dbl, up]);
    assert!(app.collect_ui().is_empty() && plat.0.load(Ordering::Relaxed) == 1);

    // 按住未跨阈值期间右键被吞掉，松手后照常弹菜单。
    let (dn, ru) = (
        UiEvent::LeftDown { x: bx, y: by },
        UiEvent::RightUp { x: bx, y: by },
    );
    push(&script, [dn, ru, up, ru]);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(script.menus.get(), 1);

    // 未跨阈值且丢失 LeftUp 时，step 清理锚点但不补发 DragEnd。
    app.drag_anchor = Some((bx, by));
    app.drag_active = false;
    app.step(&rx, &mut last_tick).unwrap();
    assert!(app.drag_anchor.is_none() && !app.drag_active);

    // 捂眼、物理态与开箱态均忽略 Poke；开箱态保持 LeftDown 立即发 DragStart。
    let now = MonoMs(5_000);
    let ignored = |a: &mut App, annoyed| a.world.handle(Event::Poke { annoyed, now }).is_empty();
    app.world
        .handle(Event::PasswordFocus { focused: true, now });
    assert!(ignored(&mut app, true));
    app.world.handle(Event::PasswordFocus {
        focused: false,
        now,
    });
    app.world.handle(Event::DragStart {
        pos: Point::new(bx, by),
    });
    assert!(ignored(&mut app, true));

    let act = OnboardAct::Package;
    let start = Event::OnboardStart {
        act,
        replay: false,
        name: String::new(),
        now,
    };
    app.feed(vec![start]).unwrap();
    push(&script, [dn]);
    assert!(matches!(
        app.collect_ui().as_slice(),
        [Event::DragStart { .. }]
    ));
    assert!(app.drag_active && ignored(&mut app, false));
}

#[test]
fn double_click_clears_poke_window_before_subsequent_clicks() {
    let plat = Arc::new(ChatCount(AtomicUsize::new(0)));
    let (mut app, _rx, script) = app_with_window(vec![]);
    app.platform = plat.clone();
    let (bx, by) = (0..app.frame.height as i32)
        .flat_map(|y| (0..app.frame.width as i32).map(move |x| (x, y)))
        .find(|&(x, y)| app.on_body(Point::new(x, y)))
        .unwrap();

    // 模拟真实双击序：首击 LeftDown/LeftUp 记入 poke_times，随后 LeftDoubleClick 清空窗口。
    assert!(is_poke(&click_at(&mut app, &script, 1_000, (0, 0)), false));
    assert_eq!(app.poke_times.len(), 1);
    app.clock = Clock::new().aged(MonoMs(1_150));
    push(
        &script,
        [
            UiEvent::LeftDoubleClick { x: bx, y: by },
            UiEvent::LeftUp { x: bx, y: by },
        ],
    );
    assert!(app.collect_ui().is_empty() && plat.0.load(Ordering::Relaxed) == 1);
    assert!(app.poke_times.is_empty());

    // 紧接着在 1800ms 窗口内 2 次轻戳均不触发 annoyed，第 3 次才触发。
    assert!(is_poke(&click_at(&mut app, &script, 1_400, (0, 0)), false));
    assert!(is_poke(&click_at(&mut app, &script, 1_700, (0, 0)), false));
    assert!(is_poke(&click_at(&mut app, &script, 2_000, (0, 0)), true));
}
