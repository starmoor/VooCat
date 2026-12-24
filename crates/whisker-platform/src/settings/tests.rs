//! 设置面板数据契约、会话扩展与令牌隔离单元测试；提醒与星期用例见 `reminder_and_weekdays`。

use super::*;

mod reminder_and_weekdays;

static SESSION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn settings_extras_session_roundtrip() {
    let _guard = SESSION_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    begin_session("小胖".into());
    assert!(model_fetcher().is_none());
    let fetcher: ModelListFetcher = std::sync::Arc::new(|req| {
        assert!(!format!("{req:?}").contains("sk-secret"));
        Ok(vec![format!("{}-m1", req.provider)])
    });
    set_model_fetcher(Some(fetcher));
    let got = model_fetcher().expect("应读到已注入回调")(ModelListRequest {
        provider: "deepseek".into(),
        base_url: String::new(),
        api_key: "sk-secret".into(),
    })
    .unwrap();
    assert_eq!(got, vec!["deepseek-m1".to_string()]);
    set_instance_names(vec![("cat-1".into(), "小胖".into())]);
    assert_eq!(current_cat_name(), "小胖");
    assert_eq!(instance_cat_name("cat-1").as_deref(), Some("小胖"));
    set_instance_cat_name("cat-1".into(), "团子".into());
    set_instance_cat_name("cat-2".into(), "橘子".into());
    set_new_cat_name(Some("团子".into()));
    push_delete_instance("cat-2".into());
    push_delete_instance("cat-2".into());
    let taken = take_session();
    assert_eq!(taken.cat_name, "小胖");
    assert_eq!(taken.new_cat_name.as_deref(), Some("团子"));
    assert_eq!(taken.delete_instance_ids, vec!["cat-2".to_string()]);
    assert_eq!(
        taken.renamed_instances,
        vec![
            ("cat-1".to_string(), "团子".to_string()),
            ("cat-2".to_string(), "橘子".to_string()),
        ]
    );
    assert_eq!(take_session(), SettingsExtras::default());
    assert!(model_fetcher().is_none());
}

#[test]
fn format_instance_row_covers_named_fallback_and_states() {
    assert_eq!(
        format_instance_row("cat-1", Some("团子"), true, true),
        "团子 (cat-1) [当前]"
    );
    assert_eq!(
        format_instance_row("cat-2", Some("橘子"), true, false),
        "橘子 (cat-2) [运行中]"
    );
    assert_eq!(
        format_instance_row("cat-3", Some("  "), false, false),
        "cat-3 [未运行]"
    );
    assert_eq!(
        format_instance_row("cat-4", None, false, false),
        "cat-4 [未运行]"
    );
}

#[test]
fn mod_row_token_usage_and_session_callbacks_roundtrip() {
    let _guard = SESSION_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    begin_session("团子".into());
    assert!(mod_handler().is_none());
    assert!(token_usage_loader().is_none());
    assert!(initial_mods().is_empty());

    let entry = ModEntryView {
        id: "default-lines".into(),
        name: "默认台词".into(),
        version: "0.1.0".into(),
        bundled: true,
        enabled: true,
        error: None,
    };
    assert_eq!(
        format_mod_row(&entry),
        "默认台词 (default-lines) v0.1.0 [内置 · 已启用]"
    );
    set_initial_mods(vec![entry]);
    assert_eq!(initial_mods().len(), 1);

    set_mod_handler(Some(std::sync::Arc::new(|_| {
        Ok(ModActionOutcome {
            mods: Vec::new(),
            message: "ok".into(),
            conflict: false,
        })
    })));
    assert!(mod_handler().is_some());
    mark_mods_reload_requested();

    let view = TokenUsageView {
        day_label: "2026-12-18".into(),
        today: TokenUsageCounts {
            requests: 2,
            input_tokens: 100,
            output_tokens: 40,
            cache_read_tokens: 30,
            cache_write_tokens: 10,
        },
        total: TokenUsageCounts {
            requests: 5,
            input_tokens: 500,
            output_tokens: 120,
            cache_read_tokens: 80,
            cache_write_tokens: 20,
        },
        by_provider: vec![TokenUsageBucketView {
            key: "deepseek".into(),
            counts: TokenUsageCounts {
                requests: 5,
                input_tokens: 500,
                output_tokens: 120,
                cache_read_tokens: 80,
                cache_write_tokens: 20,
            },
        }],
        by_model: Vec::new(),
    };
    assert_eq!(view.today.io_total(), 140);
    let text = format_token_usage_text(&view);
    assert!(text.contains("in+out 140"), "{text}");
    assert!(text.contains("in 100  out 40"), "{text}");
    assert!(text.contains("cache_read 30  cache_write 10"), "{text}");
    assert!(
        text.contains("deepseek · 5次 | in 500 / out 120 / cr 80 / cw 20"),
        "{text}"
    );
    assert!(text.contains("按模型：暂无记录"), "{text}");

    let v_clone = view.clone();
    set_token_usage_loader(Some(std::sync::Arc::new(move || v_clone.clone())));
    assert_eq!(token_usage_loader().unwrap()(), view);

    let extras = take_session();
    assert!(extras.mods_reload_requested);
    assert_eq!(current_session_token(), 0);
    assert!(mod_handler().is_none());
    assert!(token_usage_loader().is_none());
    assert!(initial_mods().is_empty());
}

#[test]
fn session_token_ignores_stale_mod_reload_after_close_and_reopen() {
    let _guard = SESSION_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_session();
    assert_eq!(current_session_token(), 0);
    assert!(!mark_mods_reload_requested_for(0));
    mark_mods_reload_requested();
    assert!(!take_session().mods_reload_requested);

    begin_session("一号".into());
    let t1 = current_session_token();
    assert_ne!(t1, 0);
    assert!(!mark_mods_reload_requested_for(t1.wrapping_add(99)));
    assert!(mark_mods_reload_requested_for(t1));
    assert!(take_session().mods_reload_requested);
    assert_eq!(current_session_token(), 0);

    // 关闭后旧令牌不得再次置位。
    assert!(!mark_mods_reload_requested_for(t1));
    assert!(!take_session().mods_reload_requested);

    // 开启新会话后，旧令牌仍应被忽略，不得污染新会话。
    begin_session("二号".into());
    let t2 = current_session_token();
    assert!(t2 != 0 && t2 != t1);
    assert!(!mark_mods_reload_requested_for(t1));
    let extras2 = take_session();
    assert_eq!(extras2.cat_name, "二号");
    assert!(!extras2.mods_reload_requested);
}

#[test]
fn settings_view_and_patch_default_ui_theme_to_system() {
    let view = SettingsView::default();
    assert_eq!(view.ui_theme, "system");
    let patch = SettingsPatch {
        ui_theme: "warm-paper".into(),
        ..SettingsPatch::default()
    };
    assert_eq!(SettingsPatch::default().ui_theme, "system");
    assert_eq!(patch.ui_theme, "warm-paper");
    assert!(format!("{patch:?}").contains("warm-paper"));
}

#[test]
fn pet_scale_pct_sanitize_and_preset_mapping() {
    assert_eq!(SettingsView::default().pet_scale_pct, PET_SCALE_PCT_DEFAULT);
    assert_eq!(
        SettingsPatch::default().pet_scale_pct,
        PET_SCALE_PCT_DEFAULT
    );
    assert_eq!(sanitize_pet_scale_pct(0), PET_SCALE_PCT_DEFAULT);
    assert_eq!(sanitize_pet_scale_pct(40), PET_SCALE_PCT_MIN);
    assert_eq!(sanitize_pet_scale_pct(240), PET_SCALE_PCT_MAX);
    assert_eq!(sanitize_pet_scale_pct(125), 125);
    assert!((pet_scale_factor(75) - 0.75).abs() < 1e-6);
    assert!((pet_scale_factor(150) - 1.50).abs() < 1e-6);
    assert_eq!(pet_scale_preset_index(75), 0);
    assert_eq!(pet_scale_preset_index(100), 1);
    assert_eq!(pet_scale_preset_index(125), 2);
    assert_eq!(pet_scale_preset_index(150), 3);
    assert_eq!(pet_scale_preset_index(130), 2);
    assert_eq!(pet_scale_pct_from_index(0), 75);
    assert_eq!(pet_scale_pct_from_index(3), 150);
    assert_eq!(pet_scale_pct_from_index(99), PET_SCALE_PCT_DEFAULT);
}

#[test]
fn live_settings_patch_coalesces_to_latest() {
    let base = LiveSettingsPatch {
        volume: 80,
        muted: false,
        autostart: false,
        wander: whisker_core::behavior::WanderFrequency::Rare,
        do_not_disturb: false,
        shadow_style: ShadowStyleSetting::Dark,
        pomodoro_focus_mins: 25,
        pomodoro_break_mins: 5,
        accessory: "none".into(),
        bubble_skin: "default".into(),
        moonlight_tint: false,
        ui_theme: "system".into(),
        pet_scale_pct: 110,
        weather_mode: WeatherModeSetting::Off,
        weather_manual: whisker_core::event::WeatherKind::Clear,
        weather_city: String::new(),
        ambient_sound: "off".into(),
        ambient_volume: 60,
        ambient_follow_pomodoro: false,
        show_debug_menu: false,
    };
    let mut second = base.clone();
    second.pet_scale_pct = 135;
    second.volume = 42;
    push_live_patch(base);
    push_live_patch(second.clone());
    assert_eq!(take_live_patch(), Some(second));
    assert_eq!(take_live_patch(), None);
}
