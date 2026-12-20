//! R109 每日心情打卡右键菜单、隐私/全屏静默落盘、周报心情微栏与宠物档案字段离线回归测试。

use std::sync::{Arc, Mutex};

use whisker_core::{
    apps::Category,
    event::Event,
    geom::Rect,
    perceive::WindowInfo,
    time::{MonoMs, local_parts},
};

use super::{App, AppDirs, SETTINGS_SESSION_TEST_LOCK, app_with_window, menu};
use crate::usage_summary::{DailyMood, mood};

fn pick_menu_action(
    app: &mut App,
    menu_choice: &std::cell::Cell<Option<usize>>,
    target: menu::ContextAction,
) {
    let now = app.clock.mono();
    let st = app.world.pomodoro_status(now);
    let mut state = menu::CompanionMenuState::from_world_at(&app.world, now);
    state.today_mood = app.today_daily_mood(now);
    let idx = menu::build_context_menu(&app.settings, &st, state)
        .iter()
        .position(|(_, act)| *act == Some(target))
        .expect("右键菜单必须包含目标项");
    menu_choice.set(Some(idx));
    app.open_context_menu().unwrap();
}

#[test]
fn daily_mood_menu_cycles_persists_and_shows_warm_bubble() {
    let dir = std::env::temp_dir().join(format!("voocat-r109-cycle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    let now = app.clock.mono();
    let offset = app.local_offset(now);
    let (today, _) = local_parts(app.clock.unix(), offset);
    assert_eq!(mood::load(&dirs).get(today), None);

    for expected in [
        DailyMood::Energized,
        DailyMood::Calm,
        DailyMood::Tired,
        DailyMood::Happy,
        DailyMood::Energized,
    ] {
        pick_menu_action(
            &mut app,
            &script.menu_choice,
            menu::ContextAction::CycleDailyMood,
        );
        assert_eq!(mood::load(&dirs).get(today), Some(expected));
        assert_eq!(app.today_daily_mood(app.clock.mono()), Some(expected));
        let bubble = app
            .world
            .speech(app.clock.mono())
            .expect("非静默场景打卡应弹出猫咪暖心气泡");
        assert_eq!(bubble, expected.cat_reply());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn daily_mood_checkin_persists_silently_under_privacy_and_fullscreen_gates() {
    let dir = std::env::temp_dir().join(format!("voocat-r109-silent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    let now = app.clock.mono();
    let offset = app.local_offset(now);
    let (today, _) = local_parts(app.clock.unix(), offset);

    // 1. 密码框聚焦门控：仍落盘但不弹气泡。
    app.feed(vec![Event::PasswordFocus { focused: true, now }])
        .unwrap();
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::CycleDailyMood,
    );
    assert_eq!(mood::load(&dirs).get(today), Some(DailyMood::Energized));
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "密码框门控下不得弹出心情气泡"
    );

    // 2. 解除密码框后进入全屏窗口门控：继续切换并落盘，但仍不弹气泡。
    let now2 = MonoMs(now.0 + 100);
    app.feed(vec![
        Event::PasswordFocus {
            focused: false,
            now: now2,
        },
        Event::Windows(vec![WindowInfo {
            id: 99,
            pid: 99,
            app: "Game".into(),
            title: "Fullscreen".into(),
            category: Category::Other,
            rect: Rect::new(0, 0, 1920, 1080),
            minimized: false,
            fullscreen: true,
        }]),
    ])
    .unwrap();
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::CycleDailyMood,
    );
    assert_eq!(mood::load(&dirs).get(today), Some(DailyMood::Calm));
    assert!(
        app.world.speech(app.clock.mono()).is_none(),
        "全屏门控下不得弹出心情气泡"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn weekly_recap_and_pet_profile_include_7_day_mood_strip() {
    let _guard = SETTINGS_SESSION_TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("voocat-r109-strip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir.clone() };
    dirs.ensure().unwrap();

    let (mut app, _rx, script) = app_with_window(vec![]);
    app.dirs = dirs.clone();

    // 1. 无心情记录时，周报气泡不含「近7天心情：」。
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::WeeklyRecap,
    );
    let empty_recap = app
        .world
        .speech(app.clock.mono())
        .expect("周报气泡应展示")
        .to_string();
    assert!(
        !empty_recap.contains("近7天心情："),
        "无心情记录时不应强行拼接心情微栏：{empty_recap}"
    );

    // 2. 打卡今日心情后，周报气泡包含 7 日心情微栏。
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::CycleDailyMood,
    );
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::WeeklyRecap,
    );
    let with_mood_recap = app
        .world
        .speech(app.clock.mono())
        .expect("打卡后周报气泡应展示")
        .to_string();
    assert!(
        with_mood_recap.contains("近7天心情：······✨"),
        "周报应包含 7 日心情微栏：{with_mood_recap}"
    );

    // 3. 打开「我的猫咪」档案卡片时，PetProfileView.mood_week_bar 应同步填充。
    let captured: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let sink = captured.clone();
    whisker_platform::pet_profile::set_dialog_opener(Some(Arc::new(move |view| {
        *sink.lock().unwrap() = Some(view.mood_week_bar.clone());
        Ok(None)
    })));
    pick_menu_action(
        &mut app,
        &script.menu_choice,
        menu::ContextAction::PetProfile,
    );
    whisker_platform::pet_profile::set_dialog_opener(None);
    assert_eq!(
        captured.lock().unwrap().as_deref(),
        Some("近7天心情：······✨")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
