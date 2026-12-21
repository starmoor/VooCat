//! 小配饰持久化同步、「我的猫咪」今日步数展示及快捷闹钟核心状态端到端单元测试。

use whisker_render::{AccessoryKind, AccessorySet};

use super::super::*;
use super::SETTINGS_SESSION_TEST_LOCK;

fn pick_action_at_now(app: &mut App, script: &Script, target: menu::ContextAction) {
    let now = app.clock.mono();
    let st = app.world.pomodoro_status(now);
    let idx = menu::build_context_menu(
        &app.settings,
        &st,
        menu::CompanionMenuState::from_world_at(&app.world, now),
    )
    .iter()
    .position(|(_, act)| *act == Some(target))
    .expect("菜单项必须存在");
    script.menu_choice.set(Some(idx));
    app.open_context_menu().unwrap();
}

#[test]
fn settings_accessory_persists_and_syncs_look() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r105-acc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, _script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    assert_eq!(app.settings.accessory, "none");
    assert_eq!(app.look.accessories, AccessorySet::EMPTY);

    let sequence = [
        ("bowtie", AccessorySet::from_single(AccessoryKind::Bowtie)),
        ("scarf", AccessorySet::from_single(AccessoryKind::Scarf)),
        (
            "straw-hat",
            AccessorySet::from_single(AccessoryKind::StrawHat),
        ),
        (
            "star-clip",
            AccessorySet::from_single(AccessoryKind::StarClip),
        ),
        ("glasses", AccessorySet::from_single(AccessoryKind::Glasses)),
        (
            "scarf,straw-hat,glasses",
            AccessorySet::EMPTY
                .equip(AccessoryKind::Scarf)
                .equip(AccessoryKind::StrawHat)
                .equip(AccessoryKind::Glasses),
        ),
        ("none", AccessorySet::EMPTY),
    ];
    for (key, expected) in sequence {
        app.settings.accessory = key.to_string();
        app.settings.accessories.clear();
        crate::settings::save(&dirs, &app.settings).unwrap();
        app.look.accessories = app.settings.accessory_set();
        assert_eq!(app.look.accessories, expected);
        let reloaded = crate::settings::load(&dirs).unwrap();
        assert_eq!(reloaded.accessory, key);
        assert_eq!(reloaded.accessory_set(), expected);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pet_profile_receives_pedometer_summary_from_world_snapshot() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r105-pedo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    let seen_pedometer = Arc::new(std::sync::Mutex::new(String::new()));
    let seen_clone = Arc::clone(&seen_pedometer);
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        *seen_clone.lock().unwrap() = view.pedometer_summary.clone();
        Ok(None)
    })));
    pick_action_at_now(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);

    let expected = {
        let snap = app.world.pedometer_snapshot();
        whisker_platform::pet_profile::format_pedometer_summary(
            snap.steps_today,
            snap.window_jumps_today,
        )
    };
    let actual = seen_pedometer.lock().unwrap().clone();
    assert_eq!(actual, expected);
    assert!(actual.contains("今日巡逻"), "步数摘要异常：{actual}");
    assert!(actual.contains("跳窗"), "步数摘要缺少跳窗文案：{actual}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_timer_starts_displays_remaining_and_cancels() {
    let (mut app, _rx, _script) = app_with_window(vec![]);
    let start_now = app.clock.mono();
    app.world.note_mono(start_now);
    app.feed(vec![Event::StartQuickTimer {
        minutes: 15,
        label: "喝口水歇歇眼~".to_string(),
    }])
    .unwrap();
    let st = app.world.quick_timer_status(app.clock.mono());
    assert!(st.active, "应启动快捷闹钟");
    assert_eq!(st.label, "喝口水歇歇眼~");

    app.feed(vec![Event::CancelQuickTimer]).unwrap();
    assert!(!app.world.quick_timer_status(app.clock.mono()).active);
}

#[test]
fn accessory_survives_mod_look_reload_and_profile_receives_focus_week_bar() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r106-acc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();
    app.settings.accessory = "scarf,glasses".into();
    assert_eq!(app.settings.accessory_kind(), AccessoryKind::Scarf);
    app.apply_mod_look();
    assert_eq!(
        app.look.accessories,
        AccessorySet::EMPTY
            .equip(AccessoryKind::Scarf)
            .equip(AccessoryKind::Glasses),
        "apply_mod_look 不得丢弃已保存的多槽位小配饰"
    );

    let seen_bar = Arc::new(std::sync::Mutex::new(String::new()));
    let seen_clone = Arc::clone(&seen_bar);
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        *seen_clone.lock().unwrap() = view.focus_week_bar.clone();
        Ok(None)
    })));
    pick_action_at_now(&mut app, &script, menu::ContextAction::PetProfile);
    whisker_platform::pet_profile::set_dialog_opener(None);
    let bar = seen_bar.lock().unwrap().clone();
    assert!(
        bar.contains("暂无记录") || bar.contains("天/"),
        "PetProfileView.focus_week_bar 应已注入：{bar}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
