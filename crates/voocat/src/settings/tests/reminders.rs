//! `apply_patch` 提醒启停、已完成项清理、星期字段持久化与视图展示测试。

use super::*;

#[test]
fn apply_patch_toggles_prunes_done_and_persists_weekdays() {
    let dirs = temp_dirs("r13b-rem");
    let platform = FakeAutostartPlatform::new(false);
    let rem_path = dirs.config_dir().join("reminders.json");
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let ms = |d: u64, h: u64, m: u64| ((d * 86_400 + h * 3600 + m * 60) - 8 * 3600) * 1_000;
    let now = ms(day, 9, 0);

    crate::reminders::update(&rem_path, |entries| {
        let mut active = crate::reminders::ReminderEntry::new_daily(
            "r-on".into(),
            "晨会".into(),
            "09:30".into(),
        )
        .with_weekdays(Some(vec![1, 2, 3, 4, 5]));
        active.snooze_until_ms = Some(now + 300_000);
        entries.push(active);
        let mut paused = crate::reminders::ReminderEntry::new_interval(
            "r-off".into(),
            "歇会".into(),
            30 * 60_000,
            None,
            None,
        );
        paused.enabled = false;
        entries.push(paused);
        let mut keep = crate::reminders::ReminderEntry::new_interval(
            "r-stay".into(),
            "原样".into(),
            60 * 60_000,
            None,
            None,
        );
        keep.last_fired_ms = Some(now - 60_000);
        keep.last_fired_day = Some("2026-12-18".into());
        keep.snooze_until_ms = Some(now + 600_000);
        keep.done_at_ms = Some(now - 10_000);
        entries.push(keep);
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r-done".into(),
            "旧单次".into(),
            ms(day, 8, 0),
            "08:00".into(),
            true,
        ));
        entries.push(crate::reminders::ReminderEntry::new_once(
            "r-todo".into(),
            "新单次".into(),
            ms(day + 1, 14, 0),
            "旧".into(),
            false,
        ));
        Ok(())
    })
    .unwrap();

    let base_patch = SettingsPatch {
        llm_enabled: false,
        llm_provider: "deepseek".into(),
        llm_model: String::new(),
        llm_base_url: String::new(),
        llm_api_key: None,
        volume: 80,
        muted: false,
        autostart: false,
        wander: WanderFrequency::Rare,
        do_not_disturb: false,
        gaze_mode: GazeMode::Action,
        shadow_style: ShadowStyleSetting::Dark,
        pet_scale_pct: 100,
        pomodoro_focus_mins: 25,
        pomodoro_break_mins: 5,
        accessory: "none".into(),
        bubble_skin: "default".into(),
        moonlight_tint: false,
        ui_theme: "system".into(),
        weather_mode: WeatherModeSetting::Off,
        weather_manual: whisker_core::event::WeatherKind::Clear,
        weather_city: String::new(),
        ambient_sound: "off".into(),
        ambient_volume: 60,
        ambient_follow_pomodoro: false,
        show_debug_menu: false,
        data_dir: None,
        add_reminders: vec![],
        remove_reminder_ids: vec![],
        set_reminder_enabled: vec![("r-on".into(), false), ("r-off".into(), true)],
        prune_done_reminders: true,
        start_new_instance: false,
        stop_instance_ids: vec![],
    };
    // 即使增删为空，仅启停/清理也应触发 reminders_changed 并落盘。
    let out = apply_patch(&dirs, &platform, &AppSettings::default(), &base_patch);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert!(out.reminders_changed);
    // 重复应用保持幂等。
    let out2 = apply_patch(&dirs, &platform, &AppSettings::default(), &base_patch);
    assert!(out2.reminders_changed);

    let mut add_patch = base_patch.clone();
    add_patch.set_reminder_enabled.clear();
    add_patch.prune_done_reminders = false;
    add_patch.add_reminders = vec![
        whisker_platform::settings::new_daily_reminder("周会".into(), "10:00".into())
            .with_weekdays(Some(vec![5, 1, 3, 1, 9])),
    ];
    let out3 = apply_patch(&dirs, &platform, &AppSettings::default(), &add_patch);
    assert!(out3.warnings.is_empty(), "{:?}", out3.warnings);

    let saved = crate::reminders::load(&rem_path).unwrap();
    assert!(!saved.iter().any(|r| r.id == "r-done"));
    let r_on = saved.iter().find(|r| r.id == "r-on").unwrap();
    assert!(!r_on.enabled);
    assert_eq!(r_on.weekdays, Some(vec![1, 2, 3, 4, 5]));
    assert_eq!(r_on.snooze_until_ms, Some(now + 300_000));
    assert!(saved.iter().find(|r| r.id == "r-off").unwrap().enabled);
    let r_stay = saved.iter().find(|r| r.id == "r-stay").unwrap();
    assert_eq!(r_stay.last_fired_ms, Some(now - 60_000));
    assert_eq!(r_stay.last_fired_day.as_deref(), Some("2026-12-18"));
    assert_eq!(r_stay.snooze_until_ms, Some(now + 600_000));
    assert_eq!(r_stay.done_at_ms, Some(now - 10_000));
    let weekly = saved.iter().find(|r| r.text == "周会").unwrap();
    assert_eq!(weekly.weekdays, Some(vec![1, 3, 5]));

    let view = build_view_at(
        &dirs,
        &platform,
        &out3.settings,
        "cat-1",
        ViewEnv {
            exe_dir: None,
            data_dir_overridden: false,
            data_dir_writable: true,
        },
        (now, 8 * 3600),
    );
    let todo = view.reminders.iter().find(|r| r.id == "r-todo").unwrap();
    assert_eq!(todo.window.as_deref(), Some("once:明天 14:00"));
    assert!(!todo.done && todo.enabled);
    let v_on = view.reminders.iter().find(|r| r.id == "r-on").unwrap();
    assert!(!v_on.enabled);
    assert_eq!(v_on.weekdays, Some(vec![1, 2, 3, 4, 5]));

    let _ = std::fs::remove_dir_all(&dirs.home);
}
