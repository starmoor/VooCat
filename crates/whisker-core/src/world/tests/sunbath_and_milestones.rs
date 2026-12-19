//! ID-54 窗台晒太阳打盹与猫抓板解压 + ID-55 纯内核里程碑计数的确定性单元测试。

use crate::{
    apps::Category,
    behavior::Behavior,
    effect::Effect,
    event::{Event, PeekBoxCommand, TreatKind, WeatherKind, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    pose::BodyMode,
    sound::SoundCue,
    stage_prop::PropKind,
    time::MonoMs,
    world::{
        EnvActKind, SCRATCH_COOLDOWN_MS, SCRATCH_DURATION_MS, SCRATCH_KEY_THRESHOLD,
        SUNBATH_AUTO_IDLE_MS, SUNBATH_DURATION_MS, World,
    },
};

fn test_world() -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, 2026_0960);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 96,
        pid: 960,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

fn has_sound(fx: &[Effect], want: SoundCue) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::PlaySound { cue, .. } if *cue == want))
}

fn has_speak(fx: &[Effect]) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::Speak { text, .. } if !text.is_empty()))
}

#[test]
fn sunbath_triggers_manually_and_automatically_outputs_warm_intensity_and_exits_safely() {
    // 1. 显式手动触发晒太阳，验证暖光强度渐显、趴卧眯眼姿态、超时自然退出。
    let mut w = test_world();
    assert!(!w.sunbath_active());
    assert_eq!(w.sunbath_intensity(), 0.0);

    w.handle(Event::Sunbath);
    assert!(w.sunbath_active());
    let i0 = w.sunbath_intensity();
    assert!(i0 > 0.0);

    let mut t = 1_000u64;
    for _ in 0..16 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let i1 = w.sunbath_intensity();
    assert!(i1 > i0 && i1 <= 1.0, "晒太阳暖光强度应平滑渐显：{i0}->{i1}");
    let p = w.pose(MonoMs(t));
    assert_eq!(p.mode, BodyMode::Lie);
    assert!(p.eye_open <= 0.35);

    // 推进超过 SUNBATH_DURATION_MS 自动收尾。
    for _ in 0..220 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if !w.sunbath_active() {
            break;
        }
    }
    assert!(
        !w.sunbath_active(),
        "超过 {SUNBATH_DURATION_MS}ms 应自然结束晒太阳"
    );

    // 2. 午后暖阳时段（14:00）空闲达 SUNBATH_AUTO_IDLE_MS 自动触发晒太阳。
    let mut w_auto = test_world();
    w_auto.set_wander(crate::behavior::WanderFrequency::Off);
    w_auto.handle(Event::LocalHour { hour: 14 });
    let mut ta = 1_000u64;
    for _ in 0..60 {
        ta += 100;
        w_auto.handle(Event::Tick { now: MonoMs(ta) });
        if w_auto.sunbath_active() {
            break;
        }
    }
    assert!(
        w_auto.sunbath_active(),
        "午后暖阳时段空闲 {SUNBATH_AUTO_IDLE_MS}ms 后应自动进入晒太阳"
    );

    // 3. WeatherKind::Sunbeam 也可自动触发，且命中全屏/密码框/免打扰/开箱/激光互斥时安全退出。
    let mut w_sun = test_world();
    w_sun.set_wander(crate::behavior::WanderFrequency::Off);
    w_sun.handle(Event::Weather(WeatherKind::Sunbeam));
    let mut ts = 1_000u64;
    for _ in 0..60 {
        ts += 100;
        w_sun.handle(Event::Tick { now: MonoMs(ts) });
        if w_sun.sunbath_active() {
            break;
        }
    }
    assert!(w_sun.sunbath_active());
    w_sun.handle(Event::Windows(vec![fullscreen_window()]));
    assert!(!w_sun.sunbath_active());
    assert_eq!(w_sun.sunbath_intensity(), 0.0);

    // 密码框、免打扰、番茄钟专注与激光互斥。
    let mut w_gate = test_world();
    w_gate.handle(Event::Sunbath);
    assert!(w_gate.sunbath_active());
    w_gate.handle(Event::LaserMode(true));
    assert!(!w_gate.sunbath_active());

    let mut w_dnd = test_world();
    w_dnd.set_do_not_disturb(true);
    w_dnd.handle(Event::Sunbath);
    assert!(!w_dnd.sunbath_active());

    let mut w_pomo = test_world();
    w_pomo.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(25, 5),
    )));
    w_pomo.handle(Event::Sunbath);
    assert!(!w_pomo.sunbath_active());
}

#[test]
fn scratch_break_triggers_on_typing_burst_mounts_prop_respects_cooldown_and_exits() {
    let mut w = test_world();
    w.set_wander(crate::behavior::WanderFrequency::Off);
    assert!(!w.scratch_break_active());

    // 模拟高频敲键盘达阈值，触发自动猫抓板解压。
    let mut t = 2_000u64;
    let mut saw_tap = false;
    let mut saw_speak = false;
    for _ in 0..SCRATCH_KEY_THRESHOLD {
        w.handle(Event::Key);
    }
    t += 100;
    let fx = w.handle(Event::Tick { now: MonoMs(t) });
    if has_sound(&fx, SoundCue::KeyTap) {
        saw_tap = true;
    }
    if has_speak(&fx) {
        saw_speak = true;
    }
    assert!(
        w.scratch_break_active(),
        "高频敲键达阈值应自动进入猫抓板解压"
    );
    assert_eq!(w.env_act_status().kind, EnvActKind::ScratchBreak);
    assert!(saw_tap, "猫抓板解压应触发 SoundCue::KeyTap 抓挠节拍");
    assert!(saw_speak, "猫抓板解压应附带解压鼓励台词");

    // 验证 ScratchPost 道具已挂载到当前骨骼姿态。
    let rig = w.rig_pose(MonoMs(t));
    assert_eq!(
        rig.stage_prop.map(|sp| sp.kind),
        Some(PropKind::ScratchPost),
        "抓挠期间应挂载 PropKind::ScratchPost"
    );

    // 推进超过 SCRATCH_DURATION_MS，猫抓板演出自然结束。
    for _ in 0..50 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if !w.scratch_break_active() {
            break;
        }
    }
    assert!(
        !w.scratch_break_active(),
        "经过 {SCRATCH_DURATION_MS}ms 后猫抓板解压应平滑结束"
    );

    // 冷却期内再次高频敲键不应重复打扰。
    for _ in 0..SCRATCH_KEY_THRESHOLD {
        w.handle(Event::Key);
    }
    t += 500;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(
        !w.scratch_break_active(),
        "长冷却 {SCRATCH_COOLDOWN_MS}ms 内高频敲键不应再次自动触发"
    );

    // 睡眠或开箱期间显式触发也应被安全门控拦截。
    let mut w_sleep = test_world();
    w_sleep.behavior.current = Behavior::Sleep;
    w_sleep.handle(Event::ScratchBreak);
    assert!(!w_sleep.scratch_break_active());

    let mut w_ob = test_world();
    w_ob.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(2_000),
    });
    w_ob.handle(Event::ScratchBreak);
    assert!(!w_ob.scratch_break_active());
}

#[test]
fn milestone_snapshot_accumulates_across_interactions() {
    let mut w = test_world();
    let m0 = w.milestone_snapshot();
    assert_eq!(m0.treats_fed, 0);
    assert_eq!(m0.sunbath_sessions, 0);
    assert_eq!(m0.scratch_sessions, 0);
    assert_eq!(m0.peek_box_swats, 0);
    assert_eq!(m0.yarn_bats, 0);

    // 1. 晒太阳 + 猫抓板各 1 次。
    w.handle(Event::Sunbath);
    w.handle(Event::StopEnvAct);
    w.handle(Event::ScratchBreak);
    w.handle(Event::StopEnvAct);

    // 2. 投喂 2 次零食。
    w.handle(Event::FeedTreat(TreatKind::Fish));
    w.handle(Event::FeedTreat(TreatKind::Tube));
    // 推进让零食结束，避免与纸箱互斥。
    let mut t = 2_000u64;
    for _ in 0..80 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if !w.treat_active() {
            break;
        }
    }

    // 3. 钻纸箱探爪 1 次后收起。
    w.handle(Event::PeekBox(PeekBoxCommand::Start));
    w.handle(Event::PeekBox(PeekBoxCommand::Swat));
    w.handle(Event::PeekBox(PeekBoxCommand::Stop));

    // 4. 毛线球生成并让猫至少拍击 1 次。
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    for _ in 0..200 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.milestone_snapshot().yarn_bats >= 1 {
            break;
        }
    }
    w.handle(Event::YarnBall(YarnCommand::Stop));

    let m1 = w.milestone_snapshot();
    assert_eq!(m1.sunbath_sessions, 1);
    assert_eq!(m1.scratch_sessions, 1);
    assert_eq!(m1.treats_fed, 2);
    assert_eq!(m1.peek_box_swats, 1);
    assert!(m1.yarn_bats >= 1);
}
