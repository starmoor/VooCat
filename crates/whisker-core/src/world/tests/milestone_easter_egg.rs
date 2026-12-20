//! 「专注里程碑解锁猫咪专属小口头禅与彩蛋动作」五档自动跃迁、防重复刷屏、手动预览与五类静默门控单元测试（ID-78）。

use super::*;
use crate::{
    apps::Category,
    behavior::Behavior,
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    time::MonoMs,
    world::{
        MAX_SPEECH_CHARS, MILESTONE_EGG_HYDRATION_THRESHOLD, MILESTONE_EGG_PLANT_THRESHOLD,
        MilestoneEggTier, MilestoneMicroAction, World,
    },
};

fn make_world(seed: u64) -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, seed);
    w.set_wander(crate::behavior::WanderFrequency::Off);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn has_speak_containing(effects: &[Effect], needle: &str) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, Effect::Speak { text, .. } if text.contains(needle)))
}

fn has_any_speak_or_sound(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, Effect::Speak { .. } | Effect::PlaySound { .. }))
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 106,
        pid: 1060,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

#[test]
fn tier_parse_round_trips_and_catchphrases_fit_bubble_limit() {
    for tier in MilestoneEggTier::ALL {
        assert_eq!(MilestoneEggTier::parse(tier.as_str()), Some(tier));
        assert_eq!(
            MilestoneEggTier::parse(&tier.as_str().to_uppercase()),
            Some(tier)
        );
        assert!(
            tier.catchphrase().chars().count() <= MAX_SPEECH_CHARS,
            "{:?} 口头禅超长",
            tier
        );
        assert!(!tier.title().is_empty());
        assert!(!tier.micro_action().as_str().is_empty());
    }
    assert_eq!(MilestoneEggTier::parse("nope"), None);
}

#[test]
fn five_tiers_auto_unlock_once_with_catchphrase_and_no_repeat_spam() {
    let mut w = make_world(2026_1060);
    let init = w.milestone_egg_snapshot();
    assert_eq!(init.unlocked_count, 0);
    assert_eq!(init.total_tiers, 5);
    assert_eq!(init.unlocked_mask, 0);
    assert!(init.unlocked.is_empty());
    assert_eq!(init.last_unlocked, None);
    assert_eq!(init.last_catchphrase, None);
    assert_eq!(init.last_micro_action, None);

    // 1. FocusChampion（番茄钟完成 1 轮）
    w.handle(Event::Pomodoro(PomodoroCommand::Start(
        PomodoroConfig::new(1, 1),
    )));
    let fx_focus = w.handle(Event::Tick {
        now: MonoMs(62_000),
    });
    assert!(
        has_speak_containing(&fx_focus, "专注达人"),
        "应触发专注达人解锁口头禅: {fx_focus:?}"
    );
    let snap = w.milestone_egg_snapshot();
    assert_eq!(snap.unlocked_count, 1);
    assert_eq!(snap.last_unlocked, Some(MilestoneEggTier::FocusChampion));
    assert_eq!(
        snap.last_micro_action,
        Some(MilestoneMicroAction::SlowBlink)
    );

    // 再推进多拍不再重复触发专注达人
    let fx_again = w.handle(Event::Tick {
        now: MonoMs(63_000),
    });
    assert!(!has_speak_containing(&fx_again, "专注达人"));

    // 停止番茄钟避免安静专注门控干扰后续测试
    w.handle(Event::Pomodoro(PomodoroCommand::Stop));

    // 2. HydrationHero（连续喝水打卡 3 次）
    for i in 0..MILESTONE_EGG_HYDRATION_THRESHOLD {
        w.handle(Event::DrinkTogether);
        let fx = w.handle(Event::Tick {
            now: MonoMs(70_000 + i * 20_000),
        });
        if i + 1 < MILESTONE_EGG_HYDRATION_THRESHOLD {
            assert!(!has_speak_containing(&fx, "补水小能手"));
        } else {
            assert!(
                has_speak_containing(&fx, "补水小能手"),
                "第 3 次喝水应解锁补水小能手: {fx:?}"
            );
        }
    }
    assert_eq!(w.milestone_egg_snapshot().unlocked_count, 2);
    assert_eq!(
        w.milestone_egg_snapshot().last_unlocked,
        Some(MilestoneEggTier::HydrationHero)
    );

    // 3. TodoSweeper（今日便签全清 1 次）
    w.handle(Event::TodoAllCleared);
    let fx_todo = w.handle(Event::Tick {
        now: MonoMs(140_000),
    });
    assert!(
        has_speak_containing(&fx_todo, "便签清扫王"),
        "便签全清后应解锁便签清扫王: {fx_todo:?}"
    );
    assert_eq!(w.milestone_egg_snapshot().unlocked_count, 3);
    assert_eq!(
        w.milestone_egg_snapshot().last_micro_action,
        Some(MilestoneMicroAction::Stretch)
    );

    // 4. PedometerWalker（步数累计达到 120 步）
    for step_idx in 0..6 {
        let base_x = 400 + (step_idx % 2) * 300;
        let next_x = base_x + 300;
        w.record_pedometer_move(Point::new(base_x, 880), Point::new(next_x, 880));
    }
    assert!(w.pedometer_snapshot().steps_today >= MILESTONE_EGG_PEDOMETER_THRESHOLD);
    let fx_ped = w.handle(Event::Tick {
        now: MonoMs(145_000),
    });
    assert!(
        has_speak_containing(&fx_ped, "桌面漫步王"),
        "步数达标后应解锁桌面漫步王: {fx_ped:?}"
    );
    assert_eq!(w.milestone_egg_snapshot().unlocked_count, 4);
    assert_eq!(
        w.milestone_egg_snapshot().last_micro_action,
        Some(MilestoneMicroAction::Hop)
    );

    // 5. GreenThumb（小花盆浇水 5 次）
    for i in 0..MILESTONE_EGG_PLANT_THRESHOLD {
        w.handle(Event::WaterPlant);
        let fx = w.handle(Event::Tick {
            now: MonoMs(150_000 + u64::from(i) * 1_000),
        });
        if i + 1 < MILESTONE_EGG_PLANT_THRESHOLD {
            assert!(!has_speak_containing(&fx, "绿植小园丁"));
        } else {
            assert!(
                has_speak_containing(&fx, "绿植小园丁"),
                "浇水 5 次后应解锁绿植小园丁: {fx:?}"
            );
        }
    }
    let final_snap = w.milestone_egg_snapshot();
    assert_eq!(final_snap.unlocked_count, 5);
    assert_eq!(final_snap.unlocked_mask, 0b1_1111);
    assert_eq!(final_snap.unlocked.len(), 5);
    assert_eq!(final_snap.last_unlocked, Some(MilestoneEggTier::GreenThumb));
    assert_eq!(
        final_snap.last_micro_action,
        Some(MilestoneMicroAction::EarWiggle)
    );

    // 全部解锁后再浇水或推进多拍，不再重复弹出任何里程碑口头禅
    w.handle(Event::WaterPlant);
    let fx_quiet = w.handle(Event::Tick {
        now: MonoMs(160_000),
    });
    for tier in MilestoneEggTier::ALL {
        assert!(!has_speak_containing(&fx_quiet, tier.title()));
    }
}

#[test]
fn preview_event_triggers_catchphrase_and_updates_snapshot() {
    let mut w = make_world(2026_1061);
    let fx = w.handle(Event::PreviewMilestoneEgg {
        tier: MilestoneEggTier::PedometerWalker,
    });
    assert!(has_speak_containing(&fx, "桌面漫步王"));
    let snap = w.milestone_egg_snapshot();
    assert_eq!(snap.unlocked_count, 1);
    assert_eq!(snap.last_unlocked, Some(MilestoneEggTier::PedometerWalker));
    assert_eq!(
        snap.last_catchphrase,
        Some(MilestoneEggTier::PedometerWalker.catchphrase())
    );
    assert_eq!(snap.last_micro_action, Some(MilestoneMicroAction::Hop));
}

#[test]
fn five_quiet_and_privacy_gates_record_unlock_silently_without_bubble_or_sound() {
    type GateCase<'a> = (&'a str, &'a dyn Fn(&mut World));
    let cases: [GateCase<'_>; 5] = [
        ("password_focus", &|w| {
            w.handle(Event::PasswordFocus {
                focused: true,
                now: MonoMs(2_000),
            });
        }),
        ("fullscreen", &|w| {
            w.handle(Event::Windows(vec![fullscreen_window()]));
        }),
        ("onboard", &|w| {
            w.handle(Event::OnboardStart {
                act: OnboardAct::Package,
                replay: true,
                name: "团子".into(),
                now: MonoMs(2_000),
            });
        }),
        ("depart", &|w| {
            w.handle(Event::RequestQuit {
                reason: "quiet_test".into(),
                now: MonoMs(2_000),
            });
        }),
        ("sleep", &|w| {
            w.behavior.current = Behavior::Sleep;
        }),
    ];

    for (label, enter_gate) in cases {
        let mut w = make_world(2026_1062);
        enter_gate(&mut w);

        let fx_preview = w.handle(Event::PreviewMilestoneEgg {
            tier: MilestoneEggTier::FocusChampion,
        });
        assert!(
            !has_any_speak_or_sound(&fx_preview),
            "{label}: 静默门控下 PreviewMilestoneEgg 不应发泡或发声: {fx_preview:?}"
        );
        let snap = w.milestone_egg_snapshot();
        assert_eq!(snap.unlocked_count, 1, "{label}: 静默期仍应记录已解锁状态");
        assert_eq!(snap.last_unlocked, Some(MilestoneEggTier::FocusChampion));

        // 再通过步数达标走自动 tick 路径验证同样只记录不发声不发泡
        for i in 0..6 {
            let bx = 400 + (i % 2) * 300;
            w.pedometer.record_horizontal_move(bx, bx + 300, 1.0);
        }
        let fx_tick = w.handle(Event::Tick { now: MonoMs(2_200) });
        assert!(
            !has_speak_containing(&fx_tick, "桌面漫步王"),
            "{label}: 静默门控下自动达标不应弹出里程碑口头禅: {fx_tick:?}"
        );
        assert!(
            w.milestone_egg_snapshot()
                .unlocked
                .contains(&MilestoneEggTier::PedometerWalker),
            "{label}: 静默门控下自动达标仍应记入已解锁集合"
        );
    }
}
