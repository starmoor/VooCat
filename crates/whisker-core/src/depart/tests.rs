//! 退出离场演出阶段步进、多主题抽样与硬超时单元测试。

use super::*;

#[test]
fn depart_completes_around_1350ms_and_cycles_door_phases() {
    let mut d = DepartState::new(MonoMs(1000), "menu".into(), false);
    assert_eq!(d.theme(), DepartTheme::Door);
    assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

    assert!(!d.tick(MonoMs(1100), 100));
    assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

    assert!(!d.tick(MonoMs(1300), 200)); // 300ms: swinging open
    assert!(matches!(d.stage_prop().phase, PropPhase::Active(o) if o > 0.2 && o < 1.0));

    assert!(!d.tick(MonoMs(1550), 250)); // 550ms: wide open, cat walking in
    assert_eq!(d.stage_prop().phase, PropPhase::Active(1.0));

    assert!(!d.tick(MonoMs(2050), 250)); // 800ms
    assert!(!d.tick(MonoMs(2280), 230)); // 1030ms: closing
    assert!(matches!(d.stage_prop().phase, PropPhase::Active(o) if o < 1.0));

    assert!(!d.tick(MonoMs(2480), 200)); // 1230ms: exiting
    assert!(matches!(d.stage_prop().phase, PropPhase::Exiting(_)));

    assert!(d.tick(MonoMs(2650), 200)); // 1430ms >= 1350ms -> done
}

#[test]
fn depart_cat_bed_and_cardboard_box_cycle_phases_and_hide_cat() {
    for (theme, kind) in [
        (DepartTheme::CatBed, PropKind::DepartBed),
        (DepartTheme::CardboardBox, PropKind::DepartBox),
    ] {
        let mut d = DepartState::with_theme(MonoMs(0), "menu".into(), false, theme);
        assert_eq!(d.theme(), theme);
        assert_eq!(d.stage_prop().kind, kind);
        assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

        let mut saw_active = false;
        let mut saw_exiting = false;
        let mut now = 0u64;
        let mut done = false;
        for _ in 0..20 {
            now += 100;
            done = d.tick(MonoMs(now), 100);
            match d.stage_prop().phase {
                PropPhase::Active(_) => saw_active = true,
                PropPhase::Exiting(_) => saw_exiting = true,
                PropPhase::Entering(_) => {}
            }
            if done {
                break;
            }
        }
        assert!(done && saw_active && saw_exiting, "theme={theme:?}");

        let end_rig = crate::rig::RigPose::from_pose(
            &DepartState::at_ms_with_theme(1200, false, theme).pose(&Pose::default()),
        );
        assert!(
            end_rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X,
            "theme={theme:?} 结束退场前应隐藏猫体"
        );
    }
}

#[test]
fn depart_theme_pick_respects_night_day_and_str_id() {
    assert_eq!(DepartTheme::from_str_id("door"), Some(DepartTheme::Door));
    assert_eq!(
        DepartTheme::from_str_id("depart-bed"),
        Some(DepartTheme::CatBed)
    );
    assert_eq!(
        DepartTheme::from_str_id("cardboard-box"),
        Some(DepartTheme::CardboardBox)
    );
    assert_eq!(DepartTheme::from_str_id("unknown"), None);

    let mut night_bed = 0usize;
    let mut day_bed = 0usize;
    for seed in 0..200u64 {
        if DepartTheme::pick(Some(23), seed) == DepartTheme::CatBed {
            night_bed += 1;
        }
        if DepartTheme::pick(Some(14), seed) == DepartTheme::CatBed {
            day_bed += 1;
        }
    }
    assert!(
        night_bed > 110 && day_bed < 60,
        "夜间应明显倾向猫窝：night={night_bed}, day={day_bed}"
    );
    // 无时段信息时 200 个种子应覆盖全部三种主题。
    let mut seen = [false; 3];
    for seed in 0..200u64 {
        match DepartTheme::pick(None, seed) {
            DepartTheme::Door => seen[0] = true,
            DepartTheme::CatBed => seen[1] = true,
            DepartTheme::CardboardBox => seen[2] = true,
        }
    }
    assert!(seen.into_iter().all(|v| v));
}

#[test]
fn depart_enforces_2s_hard_timeout_on_stall() {
    let mut d = DepartState::new(MonoMs(500), "tray".into(), true);
    // 即使单拍 dt_ms 很小（如主循环卡顿后仅送入一小步），墙上单调时钟到 2.0s 立刻结束。
    assert!(!d.tick(MonoMs(2499), 16));
    assert!(d.tick(MonoMs(2500), 16));
}

#[test]
fn depart_hides_cat_once_door_starts_closing() {
    let d = DepartState::at_ms(1020, false);
    let rig = crate::rig::RigPose::from_pose(&d.pose(&Pose::default()));
    assert!(rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X);
}
