//! ID-52「摸头呼噜」连抚节奏反馈与敏感区反应 + ID-51 桌面微天气状态机的确定性单元测试。

use crate::{
    apps::Category,
    behavior::{Behavior, MicroId},
    effect::Effect,
    event::{Event, WeatherKind},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    sound::SoundCue,
    time::MonoMs,
    world::{
        PET_PURR_ACTIVE_THRESHOLD, PET_SENSITIVE_COOLDOWN_MS, PetZone,
        WEATHER_REACTION_COOLDOWN_MS, World, classify_pet_zone,
    },
};

fn test_world() -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(200, 200);
    let pos = Point::new(800, 1080 - 200);
    let mut w = World::new(pos, size, work, 2026_0950);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 95,
        pid: 950,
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
fn pet_zone_classification_covers_all_five_zones_and_mirrors_when_facing_left() {
    let win = Rect::new(100, 200, 200, 200);
    // 朝右（facing_left = false）：头部在右侧，尾巴在左侧。
    assert_eq!(
        classify_pet_zone(Point::new(100 + 150, 200 + 50), win, false),
        PetZone::Head
    );
    assert_eq!(
        classify_pet_zone(Point::new(100 + 150, 200 + 105), win, false),
        PetZone::Chin
    );
    assert_eq!(
        classify_pet_zone(Point::new(100 + 85, 200 + 90), win, false),
        PetZone::Back
    );
    assert_eq!(
        classify_pet_zone(Point::new(100 + 110, 200 + 155), win, false),
        PetZone::Belly
    );
    assert_eq!(
        classify_pet_zone(Point::new(100 + 25, 200 + 115), win, false),
        PetZone::Tail
    );

    // 朝左（facing_left = true）：左右镜像，头部移至左侧，尾巴移至右侧。
    assert_eq!(
        classify_pet_zone(Point::new(100 + 50, 200 + 50), win, true),
        PetZone::Head
    );
    assert_eq!(
        classify_pet_zone(Point::new(100 + 175, 200 + 115), win, true),
        PetZone::Tail
    );
}

#[test]
fn comfort_zone_continuous_petting_ramps_purr_emits_sound_rewards_and_modulates_pose() {
    let mut w = test_world();
    w.behavior.facing_left = false;
    let base_pose = w.pose(MonoMs(1_000));
    let before_happy = w.needs().happiness;

    // 在下巴/头舒适区来回轻抚 1.6 秒。
    let mut t = 1_000u64;
    let mut saw_purr_sound = false;
    for i in 0..32 {
        let dx = if i % 2 == 0 { 145 } else { 165 };
        w.handle(Event::Cursor {
            pos: Point::new(w.pos.x + dx, w.pos.y + 105),
            on_body: true,
        });
        t += 50;
        let fx = w.handle(Event::Tick { now: MonoMs(t) });
        if has_sound(&fx, SoundCue::Purr) {
            saw_purr_sound = true;
        }
    }

    let status = w.petting_status();
    assert_eq!(status.zone, Some(PetZone::Chin));
    assert!(
        status.purring && status.purr_intensity >= PET_PURR_ACTIVE_THRESHOLD,
        "舒适区连续轻抚应升温进入呼噜态：{status:?}"
    );
    assert!(saw_purr_sound, "进入呼噜态后应节拍触发 SoundCue::Purr");
    assert!(
        w.needs().happiness > before_happy,
        "连抚呼噜应平滑提升开心值"
    );

    let purr_pose = w.pose(MonoMs(t));
    assert!(
        purr_pose.eye_open < base_pose.eye_open,
        "呼噜期间应叠加惬意眯眼姿态"
    );
    assert!(
        purr_pose.head_tilt > base_pose.head_tilt,
        "呼噜期间应叠加微扬下巴姿态"
    );

    // 移开光标后呼噜强度平滑回落归零。
    w.handle(Event::Cursor {
        pos: Point::new(0, 0),
        on_body: false,
    });
    for _ in 0..60 {
        t += 50;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!(w.petting_status().purr_intensity < 0.05);
}

#[test]
fn sensitive_zone_triggers_ear_flatten_protest_and_respects_cooldown() {
    let mut w = test_world();
    w.behavior.facing_left = false;

    // 短戳尾巴敏感区应立即触发飞机耳 + 短鸣 + 俏皮抗议台词。
    w.handle(Event::Cursor {
        pos: Point::new(w.pos.x + 25, w.pos.y + 115),
        on_body: true,
    });
    let fx = w.handle(Event::Poke {
        annoyed: false,
        now: MonoMs(2_000),
    });
    assert_eq!(w.active_micro_ids().0, Some(MicroId::EarFlatten));
    assert!(has_sound(&fx, SoundCue::Chirp));
    assert!(has_speak(&fx));
    assert_eq!(w.petting_status().sensitive_protest_count, 1);

    // 冷却期内再次招惹肚皮不应刷屏触发第二次抗议。
    w.handle(Event::Cursor {
        pos: Point::new(w.pos.x + 110, w.pos.y + 160),
        on_body: true,
    });
    let fx_cool = w.handle(Event::Poke {
        annoyed: false,
        now: MonoMs(2_000 + PET_SENSITIVE_COOLDOWN_MS - 1_000),
    });
    assert!(fx_cool.is_empty());
    assert_eq!(w.petting_status().sensitive_protest_count, 1);

    // 超过冷却期后持续招惹肚皮再次触发抗议。
    let mut t = 2_000 + PET_SENSITIVE_COOLDOWN_MS + 500;
    let mut protested_again = false;
    for i in 0..10 {
        let dx = if i % 2 == 0 { 105 } else { 125 };
        w.handle(Event::Cursor {
            pos: Point::new(w.pos.x + dx, w.pos.y + 160),
            on_body: true,
        });
        t += 60;
        let fx2 = w.handle(Event::Tick { now: MonoMs(t) });
        if has_speak(&fx2) {
            protested_again = true;
            break;
        }
    }
    assert!(protested_again, "冷却结束后持续招惹肚皮应再次触发抗议");
    assert_eq!(w.petting_status().sensitive_protest_count, 2);
}

#[test]
fn petting_respects_sleep_privacy_dnd_and_onboard_gates() {
    let assert_no_purr = |setup: fn(&mut World)| {
        let mut w = test_world();
        w.behavior.facing_left = false;
        setup(&mut w);
        let mut t = 2_000u64;
        for i in 0..24 {
            let dx = if i % 2 == 0 { 145 } else { 165 };
            w.handle(Event::Cursor {
                pos: Point::new(w.pos.x + dx, w.pos.y + 105),
                on_body: true,
            });
            t += 50;
            w.handle(Event::Tick { now: MonoMs(t) });
        }
        assert!(!w.petting_status().purring);
    };

    assert_no_purr(|w| {
        w.behavior.current = Behavior::Sleep;
    });
    assert_no_purr(|w| {
        w.set_do_not_disturb(true);
    });
    assert_no_purr(|w| {
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(1_500),
        });
    });
    assert_no_purr(|w| {
        w.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: "团子".into(),
            now: MonoMs(1_500),
        });
    });
}

#[test]
fn weather_switches_all_five_kinds_emits_visual_state_and_reactions() {
    let mut w = test_world();
    assert_eq!(w.weather_kind(), WeatherKind::Clear);
    assert!(w.weather_visual_state(MonoMs(1_000)).is_none());

    // 依次验证 4 种非晴微天气的切换、渐显强度与连续相位。
    let mut t = 1_000u64;
    for kind in [
        WeatherKind::Sunbeam,
        WeatherKind::Rain,
        WeatherKind::Snow,
        WeatherKind::Leaves,
    ] {
        w.handle(Event::Weather(kind));
        assert_eq!(w.weather_kind(), kind);
        let s0 = w
            .weather_visual_state(MonoMs(t))
            .expect("非 Clear 微天气应返回视觉状态");
        assert_eq!(s0.kind, kind);

        let before_reactions = w.weather_reaction_count();
        for _ in 0..35 {
            t += 100;
            w.handle(Event::Tick { now: MonoMs(t) });
        }
        let s1 = w.weather_visual_state(MonoMs(t)).expect("推进后仍应可见");
        assert!(s1.intensity > s0.intensity && s1.intensity <= 1.0);
        assert!(s1.phase_secs > 1.0);
        assert!(
            w.weather_reaction_count() > before_reactions,
            "微天气 {kind:?} 应在空闲时触发至少一次克制陪伴反应"
        );
        // 推进超过冷却以便下一种天气测试。
        t += WEATHER_REACTION_COOLDOWN_MS;
    }

    // 切回 Clear 立即静默返回 None。
    w.handle(Event::Weather(WeatherKind::Clear));
    assert!(w.weather_visual_state(MonoMs(t)).is_none());
}

#[test]
fn weather_visual_state_is_suppressed_under_safety_and_quiet_gates() {
    let check_suppressed = |setup: fn(&mut World)| {
        let mut w = test_world();
        w.handle(Event::Weather(WeatherKind::Rain));
        assert!(w.weather_visual_state(MonoMs(1_200)).is_some());
        setup(&mut w);
        assert!(w.weather_visual_state(MonoMs(2_000)).is_none());
    };

    check_suppressed(|w| {
        w.handle(Event::Windows(vec![fullscreen_window()]));
    });
    check_suppressed(|w| {
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(1_500),
        });
    });
    check_suppressed(|w| {
        w.set_do_not_disturb(true);
    });
    check_suppressed(|w| {
        w.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: "团子".into(),
            now: MonoMs(1_500),
        });
    });
    check_suppressed(|w| {
        w.handle(Event::RequestQuit {
            reason: "bye".into(),
            now: MonoMs(1_500),
        });
    });
}
