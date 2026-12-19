//! 运行时大模型回包处理、快捷聊天门控与日志脱敏单元测试。

use std::sync::{Arc, Mutex};
use whisker_core::{event::Event, geom::Point, time::MonoMs};
use whisker_platform::{
    headless::HeadlessPlatform,
    info::{ForegroundInfo, MemoryInfo, Monitor, RawWindow, SensorReport, SessionInfo},
    platform::{ControlListener, NamedLock, Platform},
    surface::{Surface, UiEvent},
};
use whisker_render::frame::Frame;

use crate::runtime::{MAX_CHAT_CHARS, tests as rt_tests};

#[derive(Default)]
struct ChatLog {
    opens: Vec<(Point, String)>,
    closes: usize,
    updates: Vec<(bool, String)>,
    queued: Vec<String>,
}
struct MockChat(Mutex<ChatLog>);

macro_rules! fwd_plat {
    ($(fn $n:ident(&self $(, $a:ident: $t:ty)*) -> $r:ty;)*) => {
        $(fn $n(&self $(, $a: $t)*) -> $r { HeadlessPlatform.$n($($a),*) })*
    };
}

impl Platform for MockChat {
    fn name(&self) -> &'static str {
        "mock-chat"
    }
    fwd_plat! {
        fn monitors(&self) -> std::io::Result<Vec<Monitor>>;
        fn cursor_pos(&self) -> std::io::Result<Point>;
        fn session(&self) -> std::io::Result<SessionInfo>;
        fn memory(&self) -> std::io::Result<MemoryInfo>;
        fn open_surface(&self, p: Point, s: Point) -> std::io::Result<Box<dyn Surface>>;
        fn open_control(&self, id: &str) -> std::io::Result<Box<dyn ControlListener>>;
        fn control_request(&self, id: &str, l: &str) -> std::io::Result<String>;
        fn local_offset_secs(&self, u: whisker_core::time::UnixMs) -> i32;
        fn capture_region(&self, r: whisker_core::geom::Rect) -> std::io::Result<Frame>;
        fn left_button_down(&self) -> std::io::Result<bool>;
        fn foreground(&self) -> std::io::Result<Option<ForegroundInfo>>;
        fn focused_is_password(&self) -> std::io::Result<bool>;
        fn visible_windows(&self) -> std::io::Result<Vec<RawWindow>>;
        fn last_input_ms(&self) -> std::io::Result<u64>;
        fn boot_time(&self) -> std::io::Result<whisker_core::time::UnixMs>;
        fn try_lock(&self, name: &str) -> std::io::Result<Option<Box<dyn NamedLock>>>;
    }
    fn open_chat_input(&self, a: Point, h: &str) -> std::io::Result<()> {
        self.0.lock().unwrap().opens.push((a, h.into()));
        Ok(())
    }
    fn close_chat_input(&self) {
        self.0.lock().unwrap().closes += 1;
    }
    fn update_chat_input(&self, b: bool, h: &str) {
        self.0.lock().unwrap().updates.push((b, h.into()));
    }
    fn drain_chat_input(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().queued)
    }
}

#[test]
fn quick_chat_gates_and_filters_submissions() {
    let plat = Arc::new(MockChat(Mutex::new(ChatLog::default())));
    let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(120, 240), None);
    app.platform = plat.clone();
    app.open_quick_chat();
    plat.0.lock().unwrap().queued =
        vec!["   ".into(), "喵".repeat(MAX_CHAT_CHARS + 1), "早安".into()];
    app.poll_quick_chat();
    let log = plat.0.lock().unwrap();
    assert_eq!((log.opens.len(), log.opens[0].0), (1, app.world.pos));
    assert!(log.updates.len() == 3 && log.updates[1].1.contains("最多"));
    assert!(log.updates[2].1.contains("没配大模型"));
    drop(log);
    app.exit_code = Some(0);
    app.open_quick_chat();
    assert!(plat.0.lock().unwrap().opens.len() == 1 && plat.0.lock().unwrap().closes >= 1);
    app.exit_code = None;
    app.feed(vec![Event::OnboardStart {
        act: whisker_core::onboard::OnboardAct::Package,
        replay: true,
        name: "小橘".into(),
        now: MonoMs(10),
    }])
    .unwrap();
    plat.0.lock().unwrap().queued.push("你好".into());
    app.poll_quick_chat();
    assert!(plat.0.lock().unwrap().queued.is_empty() && plat.0.lock().unwrap().closes >= 2);
}

#[test]
fn double_click_opens_quick_chat_on_body_and_falls_back_when_blocked() {
    struct OneShot(Vec<UiEvent>);
    macro_rules! ok_fn {
        (ref $(fn $n:ident(&self) -> $r:ty = $v:expr;)*) => { $(fn $n(&self) -> $r { $v })* };
        ($(fn $n:ident(&mut self $(, $a:ident: $t:ty)*) -> $r:ty = $v:expr;)*) => {
            $(fn $n(&mut self $(, $a: $t)*) -> $r { $v })*
        };
    }
    impl Surface for OneShot {
        fn drain(&mut self) -> Vec<UiEvent> {
            std::mem::take(&mut self.0)
        }
        ok_fn! { ref
            fn rect(&self) -> std::io::Result<whisker_core::geom::Rect> = Ok(whisker_core::geom::Rect::new(0, 0, 192, 288));
            fn dpi_scale(&self) -> f32 = 1.0;
            fn snapshot(&self) -> std::io::Result<Frame> = Err(std::io::Error::other("mock"));
        }
        ok_fn! {
            fn pump(&mut self, _t: u32) -> bool = true;
            fn start_sensors(&mut self) -> std::io::Result<SensorReport> = Err(std::io::Error::other("mock"));
            fn present(&mut self, _f: &Frame) -> std::io::Result<()> = Ok(());
            fn move_to(&mut self, _p: Point) -> std::io::Result<()> = Ok(());
            fn set_click_through(&mut self, _o: bool) -> std::io::Result<()> = Ok(());
            fn capture_mouse(&mut self, _o: bool) -> () = ();
            fn popup_menu(&mut self, _i: &[&str]) -> std::io::Result<Option<usize>> = Ok(None);
            fn rearm_sensors(&mut self) -> std::io::Result<()> = Ok(());
        }
    }
    let plat = Arc::new(MockChat(Mutex::new(ChatLog::default())));
    let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(10, 20), None);
    app.platform = plat.clone();
    let (bx, by) = (0..app.frame.height as i32)
        .flat_map(|y| (0..app.frame.width as i32).map(move |x| (x, y)))
        .find(|&(x, y)| app.on_body(Point::new(10 + x, 20 + y)))
        .expect("首帧应包含宠物不透明像素");
    let dbl = UiEvent::LeftDoubleClick { x: bx, y: by };
    app.surface = Some(Box::new(OneShot(vec![dbl])));
    assert!(app.collect_ui().is_empty() && plat.0.lock().unwrap().opens.len() == 1);
    app.exit_code = Some(0);
    app.surface = Some(Box::new(OneShot(vec![dbl])));
    assert!(matches!(
        app.collect_ui().as_slice(),
        [Event::DragStart { .. }]
    ));
    assert_eq!(plat.0.lock().unwrap().opens.len(), 1);
}

#[path = "brain_io_tests/gates_and_usage.rs"]
mod gates_and_usage;

#[test]
fn mood_chat_respects_cooldown_quiet_gates_and_offline_fallback() {
    use crate::runtime::driver::brain_io::{MOOD_CHAT_COOLDOWN_MS, compose_offline_mood_chat};
    use whisker_core::affect::Affect;

    let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(120, 240), None);
    app.reset_mood_chat_state();
    app.memory_without_brain.remember("喜欢喝热拿铁");

    // 1. 启动未满 45 分钟冷却时不触发。
    assert!(
        app.poll_mood_chat_at(MonoMs(MOOD_CHAT_COOLDOWN_MS - 1))
            .is_none()
    );

    // 2. 免打扰门控下静默，不触发也不消耗冷却。
    app.settings.do_not_disturb = true;
    app.apply_world_settings();
    assert!(
        app.poll_mood_chat_at(MonoMs(MOOD_CHAT_COOLDOWN_MS))
            .is_none()
    );
    app.settings.do_not_disturb = false;
    app.apply_world_settings();

    // 3. 离线（未配大模型）满冷却且处于平静间隙：优雅降级输出暖心规则句并结合记忆。
    let first = app
        .poll_mood_chat_at(MonoMs(MOOD_CHAT_COOLDOWN_MS))
        .expect("满 45 分钟冷却后应触发离线暖心闲聊");
    assert!(!first.dispatched_llm);
    assert_eq!(first.memory_used.as_deref(), Some("喜欢喝热拿铁"));
    assert!(first.spoken.contains("喜欢喝热拿铁"), "{}", first.spoken);
    assert_eq!(
        app.world.speech(MonoMs(MOOD_CHAT_COOLDOWN_MS)),
        Some(first.spoken.as_str())
    );
    app.world.dismiss_bubble();

    // 4. 冷却期内再次轮询不重复触发；满 45 分钟后可再次触发。
    assert!(
        app.poll_mood_chat_at(MonoMs(2 * MOOD_CHAT_COOLDOWN_MS - 1))
            .is_none()
    );
    assert!(
        app.poll_mood_chat_at(MonoMs(2 * MOOD_CHAT_COOLDOWN_MS))
            .is_some()
    );

    // 5. 校验不同三元情绪与时段组合下的离线降级文案区分度。
    let calm_night = compose_offline_mood_chat(
        Affect {
            joy: 0.1,
            fear: 0.6,
            anger: 0.0,
        },
        0.5,
        23,
        "今天工作了 2 小时",
        None,
    );
    assert!(calm_night.contains("夜里") && calm_night.contains("别太紧绷"));
    app.reset_mood_chat_state();
}

#[test]
fn personality_traits_modulate_mood_chat_cooldown_and_tone() {
    use crate::runtime::driver::brain_io::{
        MOOD_CHAT_COOLDOWN_MS, compose_offline_mood_chat_with_personality, mood_chat_cooldown_ms,
        personality_tone_cue,
    };
    use whisker_core::affect::Affect;

    // 1. 话痨度调制冷却时长：默认 50 为 45 分钟，高话痨缩短至 25 分钟，低话痨延长至 65 分钟。
    assert_eq!(mood_chat_cooldown_ms(50), MOOD_CHAT_COOLDOWN_MS);
    assert_eq!(mood_chat_cooldown_ms(100), 25 * 60 * 1_000);
    assert_eq!(mood_chat_cooldown_ms(0), 65 * 60 * 1_000);
    assert!(mood_chat_cooldown_ms(90) < mood_chat_cooldown_ms(50));
    assert!(mood_chat_cooldown_ms(10) > mood_chat_cooldown_ms(50));

    // 2. 语气提示词：中性返回 None，偏向高值/低值实时产出对应提示。
    assert!(personality_tone_cue(50, 30, 50).is_none());
    let tsundere_cue = personality_tone_cue(50, 80, 50).expect("高傲娇度应产出提示词");
    assert!(tsundere_cue.contains("傲娇"), "{tsundere_cue}");
    let clingy_chatty = personality_tone_cue(85, 20, 85).expect("高粘人高话痨应产出提示词");
    assert!(
        clingy_chatty.contains("粘人") && clingy_chatty.contains("健谈"),
        "{clingy_chatty}"
    );

    // 3. 离线规则句按傲娇度 / 粘人度 / 话痨度实时区分语气，并在运行时按高话痨度提前触发。
    let tsun_line = compose_offline_mood_chat_with_personality(
        Affect::default(),
        0.5,
        15,
        "",
        None,
        50,
        80,
        50,
    );
    assert!(tsun_line.contains("哼"), "{tsun_line}");
    let cling_line = compose_offline_mood_chat_with_personality(
        Affect::default(),
        0.5,
        15,
        "",
        None,
        85,
        20,
        80,
    );
    assert!(
        cling_line.contains("蹭蹭") && cling_line.contains("多聊两句"),
        "{cling_line}"
    );

    let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(120, 240), None);
    app.reset_mood_chat_state();
    app.settings.personality_chattiness = 100;
    app.settings.personality_tsundere = 80;
    let fast_cd = mood_chat_cooldown_ms(100);
    assert!(app.poll_mood_chat_at(MonoMs(fast_cd - 1)).is_none());
    let spoken = app
        .poll_mood_chat_at(MonoMs(fast_cd))
        .expect("高话痨度应在 25 分钟后提前触发主动闲聊");
    assert!(spoken.spoken.contains("哼"), "{}", spoken.spoken);
    app.reset_mood_chat_state();
}
