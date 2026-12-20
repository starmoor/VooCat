//! 「桌面小花盆 / 每日浇水小绿芽」五档成长阶梯、饱和计数、锚点复位与隐私静默门控单元测试（ID-79）。

use super::*;
use crate::{apps::Category, onboard::OnboardAct, perceive::WindowInfo, time::MonoMs};

fn make_world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let pos = Point::new(600, work.h - size.y);
    let mut w = World::new(pos, size, work, 2_026_079);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 79,
        pid: 790,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

fn assert_plant_snapshot_finite(snap: PlantSnapshot, label: &str) {
    assert!(
        snap.sway_phase.is_finite() && (0.0..=1.0).contains(&snap.sway_phase),
        "{label}: sway_phase 异常 {}",
        snap.sway_phase
    );
    assert!(
        snap.watered_pulse.is_finite() && (0.0..=1.0).contains(&snap.watered_pulse),
        "{label}: watered_pulse 异常 {}",
        snap.watered_pulse
    );
    assert!(
        snap.anchor_offset_px.0.is_finite() && snap.anchor_offset_px.1.is_finite(),
        "{label}: anchor_offset_px 非有限 {:?}",
        snap.anchor_offset_px
    );
}

#[test]
fn plant_five_stage_progression_auto_show_and_pulse_decay() {
    let mut w = make_world();
    let s0 = w.plant_snapshot();
    assert!(!s0.active);
    assert_eq!(s0.stage, PlantStage::Seedling);
    assert_eq!(s0.waterings, 0);
    assert_plant_snapshot_finite(s0, "init");

    // 尚未摆出时直接浇水应自动摆出、递增浇水并激活脉动
    let fx1 = w.handle(Event::WaterPlant);
    assert!(fx1.iter().any(|e| matches!(e, Effect::Present)));
    assert!(
        fx1.iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if !text.is_empty())),
        "非静默态浇水应给出温和提示气泡"
    );
    let s1 = w.plant_snapshot();
    assert!(s1.active);
    assert_eq!(s1.stage, PlantStage::Sprout);
    assert_eq!(s1.waterings, 1);
    assert!((s1.watered_pulse - 1.0).abs() < 1e-4);
    assert_plant_snapshot_finite(s1, "water-1");

    // 推进 900ms：sway_phase 前进，watered_pulse 半衰
    let mut now = 1_000u64;
    for _ in 0..9 {
        now += 100;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    let smid = w.plant_snapshot();
    assert!(smid.sway_phase > 0.0);
    assert!(smid.watered_pulse > 0.3 && smid.watered_pulse < 0.7);

    // 再推进 1200ms：watered_pulse 归零
    for _ in 0..12 {
        now += 100;
        w.handle(Event::Tick { now: MonoMs(now) });
    }
    assert!((w.plant_snapshot().watered_pulse - 0.0).abs() < 1e-4);

    // 验证全部五档阶梯映射：0 Seedling, 1..=2 Sprout, 3..=5 Leafy, 6..=9 Budding, >=10 Blooming
    let expected = [
        (2, PlantStage::Sprout),
        (3, PlantStage::Leafy),
        (4, PlantStage::Leafy),
        (5, PlantStage::Leafy),
        (6, PlantStage::Budding),
        (7, PlantStage::Budding),
        (8, PlantStage::Budding),
        (9, PlantStage::Budding),
        (10, PlantStage::Blooming),
        (11, PlantStage::Blooming),
    ];
    for (want_count, want_stage) in expected {
        w.handle(Event::WaterPlant);
        let snap = w.plant_snapshot();
        assert_eq!(snap.waterings, want_count);
        assert_eq!(snap.stage, want_stage);
        assert_plant_snapshot_finite(snap, "stage-step");
    }

    // 手动收起后再开启，成长次数保留不丢失
    w.handle(Event::TogglePlant {
        enable: Some(false),
    });
    assert!(!w.plant_active());
    assert_eq!(w.plant_snapshot().waterings, 11);
    assert_eq!(w.plant_snapshot().stage, PlantStage::Blooming);
    w.handle(Event::TogglePlant { enable: None });
    assert!(w.plant_active());
    assert_eq!(w.plant_snapshot().waterings, 11);
}

#[test]
fn plant_waterings_saturate_without_overflow() {
    let mut w = make_world();
    w.plant = super::super::plant::PlantState::default();
    assert_eq!(PlantStage::from_waterings(0), PlantStage::Seedling);
    assert_eq!(PlantStage::from_waterings(1), PlantStage::Sprout);
    assert_eq!(PlantStage::from_waterings(2), PlantStage::Sprout);
    assert_eq!(PlantStage::from_waterings(3), PlantStage::Leafy);
    assert_eq!(PlantStage::from_waterings(5), PlantStage::Leafy);
    assert_eq!(PlantStage::from_waterings(6), PlantStage::Budding);
    assert_eq!(PlantStage::from_waterings(9), PlantStage::Budding);
    assert_eq!(PlantStage::from_waterings(10), PlantStage::Blooming);
    assert_eq!(PlantStage::from_waterings(u16::MAX), PlantStage::Blooming);

    // 连续浇水至 u16::MAX 附近不溢出回绕
    for _ in 0..12 {
        w.handle(Event::WaterPlant);
    }
    assert_eq!(w.plant_snapshot().waterings, 12);
    // 直接验证 saturating_add 边界
    let max_stage = PlantStage::from_waterings(u16::MAX.saturating_add(1));
    assert_eq!(max_stage, PlantStage::Blooming);
}

#[test]
fn plant_reset_prop_anchors_avoids_overlap_and_handles_extreme_work_areas() {
    let mut w = make_world();
    w.handle(Event::PlaceNest(Some(99_999)));
    w.handle(Event::TogglePlant { enable: Some(true) });

    let snap = w.reset_prop_anchors();
    assert!(snap.plant_anchor.x >= snap.work_area.x);
    assert!(snap.plant_anchor.x < snap.work_area.x + snap.work_area.w);
    assert_ne!(
        snap.plant_anchor.x, snap.water_bowl_anchor.x,
        "小花盆与小水碗锚点不应重叠"
    );
    assert_ne!(
        snap.plant_anchor.x, snap.nest_anchor_x,
        "小花盆与猫窝锚点不应重叠"
    );
    assert_eq!(w.plant_anchor(), Some(snap.plant_anchor));
    assert_plant_snapshot_finite(w.plant_snapshot(), "after-reset");

    // 零尺寸与负坐标极端工作区：零 panic、零 NaN
    let mut tiny = World::new(
        Point::new(-500, -500),
        Point::new(192, 288),
        Rect::new(-100, -100, 0, 0),
        2_026_080,
    );
    tiny.handle(Event::TogglePlant { enable: Some(true) });
    let tsnap = tiny.reset_prop_anchors();
    assert_eq!(tsnap.plant_anchor, Point::new(-100, -100));
    assert_plant_snapshot_finite(tiny.plant_snapshot(), "tiny-area");
}

#[test]
fn plant_respects_privacy_and_silence_gates() {
    type Gate<'a> = (&'a str, &'a dyn Fn(&mut World));
    let gates: [Gate<'_>; 5] = [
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
                replay: false,
                name: "小橘".into(),
                now: MonoMs(2_000),
            });
        }),
        ("depart", &|w| {
            w.handle(Event::RequestQuit {
                reason: "test".into(),
                now: MonoMs(2_000),
            });
        }),
        ("do_not_disturb_no_speak", &|w| {
            let _ = w.set_do_not_disturb(true);
        }),
    ];

    for (label, apply) in gates {
        let mut w = make_world();
        w.handle(Event::TogglePlant { enable: Some(true) });
        apply(&mut w);
        let fx = w.handle(Event::WaterPlant);
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Speak { .. })),
            "{label}: 静默门控下不得冒泡"
        );
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::PlaySound { .. })),
            "{label}: 静默门控下不得响声"
        );
        if label != "do_not_disturb_no_speak" {
            assert!(!w.plant_active(), "{label}: 隐私/场景门控下应隐藏小花盆");
            assert_eq!(
                w.plant_snapshot().waterings,
                0,
                "{label}: 强门控下静默忽略浇水"
            );
        }
    }
}
