//! 设置面板 Mod `.zip` 导入冲突覆盖与 Token 用量映射单元测试。

use std::fs;

use whisker_core::time::LocalDay;
use whisker_platform::settings::{ModAction, format_token_usage_text};

use super::{scratch, write_valid_mod};
use crate::{
    runtime::token_usage::{TokenUsageSummary, UsageBucket, UsageTotals},
    settings::{
        mods::{ModHostSnapshot, handle_action},
        token_usage::from_summary,
    },
};

#[test]
fn import_zip_installs_detects_conflict_and_overwrites_with_force() {
    let root = scratch("import");
    let mods_dir = root.join("mods");
    let stage = root.join("stage");
    fs::create_dir_all(&mods_dir).unwrap();
    fs::create_dir_all(&stage).unwrap();

    let src = write_valid_mod(&stage, "pack-mod", "测试包", "0.1.0");
    let zip_v1 = root.join("v1.zip");
    crate::commands::pack::export_to(&src, &zip_v1, true).unwrap();

    let mut snap = ModHostSnapshot::default();
    let (out1, dirty1) = handle_action(
        &mods_dir,
        &mut snap,
        &[],
        ModAction::Import {
            zip_path: zip_v1.to_string_lossy().into_owned(),
            force: false,
        },
    )
    .unwrap();
    assert!(dirty1);
    assert!(!out1.conflict);
    assert_eq!(out1.mods[0].version, "0.1.0");

    write_valid_mod(&stage, "pack-mod", "测试包", "0.2.0");
    let zip_v2 = root.join("v2.zip");
    crate::commands::pack::export_to(&src, &zip_v2, true).unwrap();

    let (out_conflict, dirty_conflict) = handle_action(
        &mods_dir,
        &mut snap,
        &[],
        ModAction::Import {
            zip_path: zip_v2.to_string_lossy().into_owned(),
            force: false,
        },
    )
    .unwrap();
    assert!(!dirty_conflict);
    assert!(out_conflict.conflict);
    assert_eq!(out_conflict.mods[0].version, "0.1.0");

    let (out_force, dirty_force) = handle_action(
        &mods_dir,
        &mut snap,
        &[],
        ModAction::Import {
            zip_path: zip_v2.to_string_lossy().into_owned(),
            force: true,
        },
    )
    .unwrap();
    assert!(dirty_force);
    assert!(!out_force.conflict);
    assert_eq!(out_force.mods[0].version, "0.2.0");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn token_usage_mapping_handles_empty_today_total_and_four_fields() {
    let day1 = LocalDay(20261218);
    let empty_view = from_summary(&TokenUsageSummary::default(), day1);
    assert_eq!(empty_view.day_label, "2026-12-18");
    assert_eq!(empty_view.today.requests, 0);
    assert_eq!(empty_view.total.io_total(), 0);
    let empty_text = format_token_usage_text(&empty_view);
    assert!(empty_text.contains("今日（2026-12-18） · 0 次请求"));
    assert!(empty_text.contains("cache_read 0  cache_write 0"));
    assert!(empty_text.contains("按服务商：暂无记录"));

    let summary = TokenUsageSummary {
        total: UsageTotals {
            requests: 3,
            input_tokens: 400,
            output_tokens: 120,
            cache_read_tokens: 70,
            cache_write_tokens: 55,
        },
        by_day: vec![
            UsageBucket {
                key: "2026-12-18".into(),
                totals: UsageTotals {
                    requests: 2,
                    input_tokens: 100,
                    output_tokens: 20,
                    cache_read_tokens: 60,
                    cache_write_tokens: 15,
                },
            },
            UsageBucket {
                key: "2026-12-17".into(),
                totals: UsageTotals {
                    requests: 1,
                    input_tokens: 300,
                    output_tokens: 100,
                    cache_read_tokens: 10,
                    cache_write_tokens: 40,
                },
            },
        ],
        by_provider: vec![UsageBucket {
            key: "deepseek".into(),
            totals: UsageTotals {
                requests: 2,
                input_tokens: 100,
                output_tokens: 20,
                cache_read_tokens: 60,
                cache_write_tokens: 15,
            },
        }],
        by_model: vec![UsageBucket {
            key: "deepseek-chat".into(),
            totals: UsageTotals {
                requests: 2,
                input_tokens: 100,
                output_tokens: 20,
                cache_read_tokens: 60,
                cache_write_tokens: 15,
            },
        }],
    };

    let view = from_summary(&summary, day1);
    assert_eq!(view.today.requests, 2);
    assert_eq!(view.today.input_tokens, 100);
    assert_eq!(view.today.output_tokens, 20);
    assert_eq!(view.today.cache_read_tokens, 60);
    assert_eq!(view.today.cache_write_tokens, 15);
    assert_eq!(view.today.io_total(), 120);
    assert_eq!(view.total.io_total(), 520);

    let text = format_token_usage_text(&view);
    assert!(text.contains("今日（2026-12-18） · 2 次请求（in+out 120）"));
    assert!(text.contains("in 100  out 20"));
    assert!(text.contains("cache_read 60  cache_write 15"));
    assert!(text.contains("累计 · 3 次请求（in+out 520）"));
    assert!(text.contains("cache_read 70  cache_write 55"));
    assert!(text.contains("deepseek · 2次 | in 100 / out 20 / cr 60 / cw 15"));
}
