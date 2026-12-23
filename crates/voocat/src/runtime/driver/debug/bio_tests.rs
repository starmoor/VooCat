//! Phase 2 T6 调试面板四分区、仅内存 `BioTuning` 覆盖、`BioAuditRing` 采集与控制协议离线单测。

use std::fs;

use whisker_core::{effect::Effect, geom::Point, logging::LogLevel, time::MonoMs};
use whisker_platform::bio_debug::{
    BIO_LOG_TARGET, BioAuditEvent, BioDebugAction, BioStateWrite, BioTimeStep, GrowthPacePreset,
    MAX_RECENT_BIO_LOGS,
};

use super::bio_panel::{BIO_TUNING_WIN7_BANNER, BioDebugPanelView};
use crate::runtime::{
    control, status,
    tests::{app, monitors},
};

fn contains_color_emoji(text: &str) -> bool {
    text.chars().any(|ch| {
        let cp = ch as u32;
        cp == 0xFE0F || (0x2600..=0x27BF).contains(&cp) || (0x1F000..=0x1FAFF).contains(&cp)
    })
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("voocat-bio-debug-{tag}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn four_section_panel_builds_all_sections_and_stays_win7_emoji_free() {
    let (mut instance, _rx) = app(monitors(), Point::new(100, 100), None);
    let snap = instance.build_bio_debug_snapshot();
    let panel = BioDebugPanelView::from_snapshot(&snap);

    assert_eq!(panel.override_banner, None);
    assert!(!panel.show_reset_tuning);
    assert_eq!(panel.sections.len(), 4);
    assert_eq!(panel.sections[0].id, "telemetry");
    assert_eq!(panel.sections[1].id, "state_and_time");
    assert_eq!(panel.sections[2].id, "tuning");
    assert_eq!(panel.sections[3].id, "guide_and_audit");
    assert_eq!(panel.sections[1].buttons.len(), 4);
    assert_eq!(panel.sections[2].buttons.len(), 5);

    let plain = panel.render_plain_text();
    assert!(
        !contains_color_emoji(&plain),
        "默认面板不得包含彩色 Emoji:\n{plain}"
    );
    assert!(plain.contains("实时生理遥测"));
    assert!(plain.contains("状态写入与时间推进"));
    assert!(plain.contains("BioTuning 运行时覆盖"));
    assert!(plain.contains("计算型指南"));
    assert!(plain.contains("日维持热量"));

    // 切换到 20.0× 后检查警示条与 Win7 兼容性。
    instance
        .handle_bio_debug_action(
            BioDebugAction::SetGrowthPacePreset(GrowthPacePreset::Turbo),
            MonoMs(1_000),
        )
        .unwrap();
    let overridden_snap = instance.build_bio_debug_snapshot();
    let overridden_panel = BioDebugPanelView::from_snapshot(&overridden_snap);
    assert_eq!(
        overridden_panel.override_banner,
        Some(BIO_TUNING_WIN7_BANNER)
    );
    assert!(overridden_panel.show_reset_tuning);
    let overridden_plain = overridden_panel.render_plain_text();
    assert!(
        !contains_color_emoji(&overridden_plain),
        "覆盖警示条与面板不得包含彩色 Emoji:\n{overridden_plain}"
    );
    assert!(overridden_plain.contains(BIO_TUNING_WIN7_BANNER));
}

#[test]
fn bio_tuning_override_and_reset_stay_in_memory_and_emit_audit_logs() {
    let dir = temp_dir("in-memory-tuning");
    let (mut instance, _rx) = app(monitors(), Point::new(120, 120), None);
    instance.dirs = whisker_core::paths::AppDirs { home: dir.clone() };
    instance.profile_path = dir.join("profile.json");

    // 1. 切换快捷档位 + 自定义调参覆盖。
    instance
        .handle_bio_debug_action(
            BioDebugAction::SetGrowthPacePreset(GrowthPacePreset::Turbo),
            MonoMs(2_000),
        )
        .unwrap();
    let mut custom = instance.bio_debug_tuning();
    custom.fat_gain_kcal_base = 60.0;
    custom.trust_daily_cap_override = Some(8.0);
    instance
        .handle_bio_debug_action(BioDebugAction::ApplyTuning(custom), MonoMs(2_500))
        .unwrap();

    let snap = instance.build_bio_debug_snapshot();
    assert!(snap.tuning.is_overridden());
    assert!((snap.tuning.growth_pace - 20.0).abs() < 1e-4);
    assert!((snap.tuning.fat_gain_kcal_base - 60.0).abs() < 1e-4);
    assert_eq!(snap.tuning.trust_daily_cap_override, Some(8.0));
    // 验证 BioTuning 已真实写入 World 内存调参表。
    assert!((instance.world.bio_tuning().growth_pace - 20.0).abs() < 1e-4);
    assert!((instance.world.bio_tuning().kcal_per_fat_gain - 3.0).abs() < 1e-4);
    assert_eq!(
        instance.world.bio_tuning().trust_daily_cap_override,
        Some(8.0)
    );

    let lines = instance.bio_debug.audit_ring().formatted_lines();
    assert!(lines.iter().any(|l| {
        l.contains("event=debug_tuning_override")
            && l.contains("growth_pace=5.0->20.0")
            && l.contains("persisted=false")
    }));
    assert!(lines.iter().any(|l| {
        l.contains("event=debug_tuning_override")
            && l.contains("fat_gain_kcal_base=90.0->60.0")
            && l.contains("persisted=false")
    }));

    // 2. 落盘 profile.json 与 settings.toml，验证绝不包含 BioTuning 覆盖。
    instance.save_profile();
    crate::settings::save(&instance.dirs, &instance.settings).unwrap();
    let profile_raw = fs::read_to_string(&instance.profile_path).unwrap();
    assert!(!profile_raw.contains("growth_pace"));
    assert!(!profile_raw.contains("fat_gain_kcal_base"));
    assert!(!profile_raw.contains("trust_daily_cap_override"));

    let settings_path = crate::settings::path(&instance.dirs);
    let settings_raw = fs::read_to_string(&settings_path).unwrap();
    assert!(!settings_raw.contains("growth_pace"));
    assert!(!settings_raw.contains("fat_gain_kcal_base"));
    assert!(!settings_raw.contains("trust_daily_cap_override"));

    // 3. 一键恢复默认：警示条消失，且发射 debug_tuning_reset 审计日志。
    instance
        .handle_bio_debug_action(BioDebugAction::ResetTuning, MonoMs(3_000))
        .unwrap();
    let reset_snap = instance.build_bio_debug_snapshot();
    assert!(!reset_snap.tuning.is_overridden());
    assert_eq!(reset_snap.override_banner, None);
    let reset_panel = BioDebugPanelView::from_snapshot(&reset_snap);
    assert_eq!(reset_panel.override_banner, None);
    assert!(!reset_panel.show_reset_tuning);
    let after_lines = instance.bio_debug.audit_ring().formatted_lines();
    assert!(after_lines.iter().any(|l| {
        l.contains("event=debug_tuning_reset")
            && l.contains("growth_pace=20.0->5.0")
            && l.contains("persisted=false")
    }));

    // 4. 新建实例自动回归默认值（重启归零）。
    let (fresh, _rx2) = app(monitors(), Point::new(120, 120), None);
    assert!(!fresh.bio_debug_tuning().is_overridden());
    assert!((instance.world.bio_tuning().growth_pace - 5.0).abs() < 1e-4);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn state_write_and_time_steps_update_world_and_capture_bio_audit_logs() {
    let (mut instance, _rx) = app(monitors(), Point::new(100, 100), None);
    let write = BioStateWrite {
        body_fat: 66.0,
        muscle: 48.0,
        stomach_fullness: 0.72,
        treat_satiation: 0.45,
        energy_balance: 85.0,
        social_battery: 0.80,
        trust: 80.0,
        affect: [0.6, 0.0, 0.0],
    };
    instance
        .handle_bio_debug_action(BioDebugAction::ApplyState(write), MonoMs(1_000))
        .unwrap();

    let snap = instance.build_bio_debug_snapshot();
    assert!((snap.state.body_fat - 66.0).abs() < 1e-3);
    assert!((snap.state.muscle - 48.0).abs() < 1e-3);
    assert!((snap.state.stomach_fullness - 0.72).abs() < 1e-3);
    assert!((snap.state.treat_satiation - 0.45).abs() < 1e-3);
    assert!((snap.state.energy_balance - 85.0).abs() < 1e-3);
    assert!((snap.state.social_battery - 0.80).abs() < 1e-3);
    assert!((snap.state.trust - 80.0).abs() < 1e-3);
    assert!(snap.telemetry.belly_unlocked);
    // 验证已真实作用于 World 内核而非影子字段。
    assert!((instance.world.needs().weight - 66.0).abs() < 1e-3);
    assert!((instance.world.affect().joy - 0.6).abs() < 1e-3);
    assert!((instance.world.stomach().stomach_fullness - 0.72).abs() < 1e-3);
    assert!((instance.world.stomach().treat_satiation - 0.45).abs() < 1e-3);
    assert!((instance.world.metabolic_tracker().energy_balance - 85.0).abs() < 1e-3);
    assert!((instance.world.social_battery().level - 0.80).abs() < 1e-3);
    assert!((instance.world.trust_state().value() - 80.0).abs() < 1e-3);

    // 在线 +1h 步进。
    instance
        .handle_bio_debug_action(
            BioDebugAction::FastForward(BioTimeStep::Plus1Hour),
            MonoMs(2_000),
        )
        .unwrap();

    // 离线 +3d 追赶（触发 World::handle_catch_up 的 target="bio" 审计日志）。
    instance
        .handle_bio_debug_action(
            BioDebugAction::FastForward(BioTimeStep::Offline3Days),
            MonoMs(3_000),
        )
        .unwrap();

    let lines = instance.bio_debug.audit_ring().formatted_lines();
    assert!(lines.iter().any(|l| l.contains("event=debug_state_write")));
    assert!(
        lines
            .iter()
            .any(|l| l.contains("event=debug_fast_forward") && l.contains("reason=plus_1h"))
    );
    assert!(lines.iter().any(|l| l.contains("event=offline_catchup")));
    assert!(
        lines
            .iter()
            .any(|l| l.contains("event=debug_fast_forward") && l.contains("reason=offline_3d"))
    );
}

#[test]
fn bio_audit_ring_truncates_to_latest_ten_and_filters_target_bio() {
    let (mut instance, _rx) = app(monitors(), Point::new(100, 100), None);

    // 非 target="bio" 日志不应进入 BioAuditRing。
    instance
        .execute(Effect::Log {
            level: LogLevel::Info,
            target: "behavior".into(),
            message: "idle".into(),
        })
        .unwrap();
    assert!(instance.bio_debug.audit_ring().is_empty());

    // 连续写入 14 条 target="bio" 日志，仅保留最近 10 条。
    for idx in 0..(MAX_RECENT_BIO_LOGS + 4) {
        instance
            .execute(Effect::Log {
                level: LogLevel::Info,
                target: BIO_LOG_TARGET.into(),
                message: format!("event=habit_update reason=play_complete slot=seq_{idx}"),
            })
            .unwrap();
    }

    assert_eq!(instance.bio_debug.audit_ring().len(), MAX_RECENT_BIO_LOGS);
    let lines = instance.bio_debug.audit_ring().formatted_lines();
    assert_eq!(lines.len(), MAX_RECENT_BIO_LOGS);
    assert!(
        lines[0].contains("slot=seq_4"),
        "最早应保留 seq_4: {:?}",
        lines[0]
    );
    assert!(
        lines[MAX_RECENT_BIO_LOGS - 1].contains("slot=seq_13"),
        "最新应为 seq_13: {:?}",
        lines[MAX_RECENT_BIO_LOGS - 1]
    );
}

#[test]
fn bio_debug_control_commands_and_status_json_expose_four_sections() {
    let (mut instance, _rx) = app(monitors(), Point::new(100, 100), None);

    let cmd = control::parse(r#"{"cmd":"bio-debug","op":"set-pace","preset":"20x"}"#).unwrap();
    let resp = control::handle(&mut instance, cmd);
    assert_eq!(resp["ok"], true);
    assert_eq!(resp["overridden"], true);
    assert_eq!(resp["persisted"], false);
    assert_eq!(resp["override_banner"], BIO_TUNING_WIN7_BANNER);
    assert_eq!(resp["panel"]["sections"].as_array().unwrap().len(), 4);

    let status_val = status::status(&instance);
    assert_eq!(status_val["bio_debug"]["overridden"], true);
    assert_eq!(
        status_val["bio_debug"]["override_banner"],
        BIO_TUNING_WIN7_BANNER
    );
    assert_eq!(
        status_val["bio_debug"]["panel"]["sections"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    let reset_cmd = control::parse(r#"{"cmd":"bio-debug","op":"reset-tuning"}"#).unwrap();
    let reset_resp = control::handle(&mut instance, reset_cmd);
    assert_eq!(reset_resp["ok"], true);
    assert_eq!(reset_resp["overridden"], false);
    assert!(reset_resp["override_banner"].is_null());
}

#[test]
fn raw_bio_logs_from_core_parse_into_exact_audit_events() {
    let (mut instance, _rx) = app(monitors(), Point::new(100, 100), None);
    let cases = [
        (
            "feed outcome=refused_full food=meal fullness=0.88 satiation=0.00 joy_scale=0.00 kcal=0.0",
            BioAuditEvent::FeedRefusedFull,
        ),
        (
            "social transition=overstimulated_enter level=0.18 overstimulated=true",
            BioAuditEvent::OverstimulatedEnter,
        ),
        (
            "social transition=overstimulated_exit level=0.58 overstimulated=false",
            BioAuditEvent::OverstimulatedExit,
        ),
        (
            "event=circadian_update reason=daily_ema mean_hour=16.50 offset=+0.00->+0.08(+0.075)",
            BioAuditEvent::CircadianUpdate,
        ),
        (
            "event=trust_delta reason=feed_hungry trust=35.00->35.45(+0.45) daily=0.45/5.00",
            BioAuditEvent::TrustDelta,
        ),
        (
            "event=belly_trust_unlocked trust=78.10 peak=78.10",
            BioAuditEvent::BellyTrustUnlocked,
        ),
        (
            "event=habit_update reason=engagement habit=yarn_ball weight=1.00->1.06(+0.06)",
            BioAuditEvent::HabitUpdate,
        ),
    ];

    for (msg, _) in cases {
        instance
            .execute(Effect::Log {
                level: LogLevel::Info,
                target: BIO_LOG_TARGET.into(),
                message: msg.into(),
            })
            .unwrap();
    }

    let entries = instance.bio_debug.audit_ring().snapshot();
    assert_eq!(entries.len(), cases.len());
    for (entry, (_, expected)) in entries.iter().zip(cases.iter()) {
        assert_eq!(entry.event, *expected, "解析事件不匹配: {:?}", entry);
    }
}
