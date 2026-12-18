//! token 用量持久化与只读汇总查询单元测试。

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

fn temp_file(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-token-usage-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    dir.join(FILE_NAME)
}

#[test]
fn records_aggregates_and_ignores_empty() {
    let file = temp_file("agg");
    let day1 = LocalDay(20261218);
    let day2 = LocalDay(20261219);
    assert_eq!(load_summary_from(&file), TokenUsageSummary::default());

    record_at(
        &file,
        day1,
        "deepseek",
        "deepseek-chat",
        TokenUsage::default(),
    )
    .unwrap();
    assert!(!file.exists(), "空用量不应创建记录文件");

    record_at(
        &file,
        day1,
        "deepseek\n",
        "deepseek-chat",
        TokenUsage {
            input_tokens: 100,
            output_tokens: 20,
            cache_read_tokens: 60,
            cache_write_tokens: 0,
        },
    )
    .unwrap();
    record_at(
        &file,
        day1,
        "deepseek",
        "deepseek-chat",
        TokenUsage {
            input_tokens: 50,
            output_tokens: 10,
            cache_read_tokens: 20,
            cache_write_tokens: 0,
        },
    )
    .unwrap();
    record_at(
        &file,
        day2,
        "   ",
        "glm-4",
        TokenUsage {
            input_tokens: 300,
            output_tokens: 100,
            cache_read_tokens: 0,
            cache_write_tokens: 40,
        },
    )
    .unwrap();

    let summary = load_summary_from(&file);
    assert_eq!(summary.total.requests, 3);
    assert_eq!(summary.total.input_tokens, 450);
    assert_eq!(summary.total.output_tokens, 130);
    assert_eq!(summary.total.cache_read_tokens, 80);
    assert_eq!(summary.total.cache_write_tokens, 40);
    assert_eq!(summary.total.total_tokens(), 580);
    assert_eq!(summary.today(day1).total_tokens(), 180);
    assert_eq!(summary.today(day2).total_tokens(), 400);
    assert_eq!(summary.by_provider[0].key, "unknown");
    assert_eq!(summary.by_provider[1].key, "deepseek");
    assert_eq!(summary.by_model[0].key, "glm-4");
    assert_eq!(summary.by_model[1].key, "deepseek-chat");
    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn corrupt_file_recovers_silently() {
    let file = temp_file("corrupt");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, b"{not valid json").unwrap();
    assert_eq!(load_summary_from(&file), TokenUsageSummary::default());

    record_at(
        &file,
        LocalDay(20261218),
        "glm",
        "glm-4.5",
        TokenUsage {
            input_tokens: 10,
            output_tokens: 5,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
    )
    .unwrap();
    assert_eq!(load_summary_from(&file).total.total_tokens(), 15);
    let _ = fs::remove_dir_all(file.parent().unwrap());
}
