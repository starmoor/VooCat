//! 运行时大模型改写防覆盖与 mod speech 钩子替换时长的单元测试。

use super::{
    brain::{outcome, react, scratch},
    *,
};
use crate::runtime::brain::{Brain, Memory};
use whisker_core::{effect::Effect, mind::Reason};

#[test]
fn a_rewrite_that_would_clobber_another_line_is_dropped_and_logged() {
    let dir = scratch("clobber");
    let log = dir.join("voocat.log");
    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    app.brain = Some(Brain::fake(Memory::default(), |_| unreachable!()));
    // 气泡里是刚回答主人的那句，不是规则版那句。换说法晚到了，顶掉它等于把回答吞了。
    app.world.say("记住啦，小徐。", app.clock.mono(), 6000);
    app.use_brain_reply(react(), outcome("主人回来啦，消失了好久。", vec![]));
    assert_eq!(app.world.speech(app.clock.mono()), Some("记住啦，小徐。"));
    // 主人看不到的那句要留得下痕，事后查“大模型那句怎么没说”有着落。
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("\"target\":\"llm\"")
            && text.contains("气泡里正说着别的")
            && text.contains("主人回来啦，消失了好久。"),
        "{text}"
    );
    // 气泡收了以后，换了说法的那句照样值得说。
    app.world.say("", MonoMs(0), 0);
    app.use_brain_reply(react(), outcome("主人回来啦，消失了好久。", vec![]));
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("主人回来啦，消失了好久。")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 一个装着改写型 speech 钩子的实例：钩子把每一句都换成 `line`。连带临时目录一起交回，用完删。
fn app_with_rewriting_mod(
    tag: &str,
    line: &str,
) -> (App, Receiver<ControlRequest>, std::path::PathBuf) {
    let dir = scratch(tag);
    let polite = dir.join("mods").join("polite");
    std::fs::create_dir_all(&polite).unwrap();
    std::fs::write(
        polite.join("mod.toml"),
        "id = \"polite\"\nname = \"polite\"\nversion = \"0.1.0\"\npermissions = [\"speak\"]\n",
    )
    .unwrap();
    std::fs::write(
        polite.join("init.lua"),
        format!("voocat.on(\"speech\", function() return {line:?} end)\n"),
    )
    .unwrap();
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.mods = crate::runtime::mods::Mods::load(dir.join("mods"), &app.clock).0;
    (app, rx, dir)
}

#[test]
fn a_mod_rewrite_stays_up_for_at_least_five_seconds() {
    let (mut app, _rx, dir) = app_with_rewriting_mod("rewrite", "劳驾，喝口水再忙，好吗？");
    // 规则版的反应话只有三秒。改写后的话比它长，不该跟着只挂三秒。
    app.execute(Effect::Speak {
        reason: Reason::Petted {
            action: whisker_core::stats::Action::Pet,
        },
        text: "喵～".into(),
        ms: 3000,
    })
    .unwrap();
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("劳驾，喝口水再忙，好吗？")
    );
    app.clock = app.clock.clone().aged(MonoMs(3500));
    assert_eq!(
        app.world.speech(app.clock.mono()),
        Some("劳驾，喝口水再忙，好吗？"),
        "三秒半还在"
    );
    app.clock = app.clock.clone().aged(MonoMs(1600));
    assert!(app.world.speech(app.clock.mono()).is_none(), "五秒一过就收");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mod_rewrite_replaces_the_rule_line_before_any_frame_shows_it() {
    use crate::runtime::control::{Control, handle};
    use whisker_core::perceive::Lifecycle;
    let (mut app, rx, dir) = app_with_rewriting_mod("draw", "喵改写");
    let log = dir.join("voocat.log");
    app.logger = Logger::to_file(LogLevel::Info, &log).unwrap();
    // 主人离开了五分钟回来，下一拍心思会说一句招呼。
    handle(
        &mut app,
        Control::SimSession {
            what: Lifecycle::Lock,
            ago_ms: 5 * 60_000,
        },
    );
    handle(
        &mut app,
        Control::SimSession {
            what: Lifecycle::Unlock,
            ago_ms: 0,
        },
    );
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    // 规则版那句由内核先说出口，运行时在同一拍里换成改写后的，之后才上屏。
    // 上屏时记下的每一行 say 都该是改写后的那句，规则版那句一帧都没画出去过。
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let said: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("\"target\":\"say\""))
        .collect();
    assert!(!said.is_empty(), "{text}");
    assert!(said.iter().all(|line| line.contains("喵改写")), "{said:?}");
    assert_eq!(app.world.speech(app.clock.mono()), Some("喵改写"));
    let _ = std::fs::remove_dir_all(&dir);
}
