//! 长期记忆分级权重、自动压缩与向后兼容读写单元测试（`ID-09`）。

use super::memory::{
    COMPACT_SOFT_CAP, CORE_PREFIX, Memory, MemoryTier, PROMPT_CHAR_BUDGET, SUMMARY_PREFIX,
};
use crate::profile::{MAX_MEMORY_NOTES, MAX_NOTE_CHARS};

#[test]
fn legacy_memory_json_deserializes_and_roundtrips_losslessly() {
    let dir = std::env::temp_dir().join(format!("voocat-mem-r15-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("memory.json");

    assert!(Memory::load(&path).unwrap().is_none());

    // 旧版 memory.json 仅有 notes 字符串数组。
    let legacy = r#"{"notes":["叫我小徐","喜欢喝冰美式","今天下雨了"]}"#;
    std::fs::write(&path, legacy).unwrap();
    let loaded = Memory::load(&path).unwrap().unwrap();
    assert_eq!(loaded.notes(), &["叫我小徐", "喜欢喝冰美式", "今天下雨了"]);
    assert_eq!(Memory::tier_of(&loaded.notes()[0]), MemoryTier::Core);
    assert_eq!(Memory::tier_of(&loaded.notes()[1]), MemoryTier::Core);
    assert_eq!(Memory::tier_of(&loaded.notes()[2]), MemoryTier::Routine);

    // 保存再读回保持完全一致。
    loaded.save(&path).unwrap();
    let again = Memory::load(&path).unwrap().unwrap();
    assert_eq!(again, loaded);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compaction_preserves_all_core_facts_and_bounds_count_and_chars() {
    let mut mem = Memory::default();
    mem.remember("叫我小徐");
    mem.remember("对花生过敏");
    mem.remember("生日是 5 月 20 日");
    mem.remember_core("书房窗户朝南");

    // 写入大量普通琐碎记录，超过上限触发自动压缩。
    for i in 0..80 {
        mem.remember(&format!("今天整理桌面第 {i} 次"));
    }

    assert!(
        mem.notes().len() <= MAX_MEMORY_NOTES,
        "条数应受上限控制，实得 {}",
        mem.notes().len()
    );
    for core in [
        "叫我小徐",
        "对花生过敏",
        "生日是 5 月 20 日",
        "书房窗户朝南",
    ] {
        assert!(
            mem.notes().iter().any(|n| n.contains(core)),
            "核心事实「{core}」在压缩后必须 100% 保留：{:?}",
            mem.notes()
        );
    }
    assert!(
        mem.notes()
            .iter()
            .any(|n| Memory::tier_of(n) == MemoryTier::Summary),
        "超上限后应生成早期记忆摘要条目"
    );
    for note in mem.notes() {
        assert!(
            note.chars().count() <= MAX_NOTE_CHARS,
            "单条记忆不得超长：{note}"
        );
    }

    let prompt = mem.prompt_block();
    assert!(
        prompt.chars().count() <= PROMPT_CHAR_BUDGET,
        "提示词记忆块字符数应受预算控制，实得 {}",
        prompt.chars().count()
    );
    for core in [
        "叫我小徐",
        "对花生过敏",
        "生日是 5 月 20 日",
        "书房窗户朝南",
    ] {
        assert!(prompt.contains(core), "提示词应优先包含核心事实：{core}");
    }
}

#[test]
fn repeated_mention_promotes_routine_to_core_and_survives_compaction() {
    let mut mem = Memory::default();
    mem.remember("周五晚上看电影");
    assert_eq!(Memory::tier_of(&mem.notes()[0]), MemoryTier::Routine);

    // 再次提及强化为核心事实。
    mem.remember("周五晚上看电影");
    assert_eq!(mem.notes().len(), 1);
    assert_eq!(Memory::tier_of(&mem.notes()[0]), MemoryTier::Core);
    assert!(mem.notes()[0].starts_with(CORE_PREFIX));

    for i in 0..40 {
        mem.remember(&format!("随手记录 {i}"));
    }
    assert!(mem.compact());
    assert!(
        mem.notes().iter().any(|n| n.contains("周五晚上看电影")),
        "被重复提及强化的条目压缩后必须保留"
    );
}

#[test]
fn forget_removes_core_routine_and_summary_entries_accurately() {
    let mut mem = Memory::default();
    mem.remember("对海鲜过敏");
    for i in 0..35 {
        mem.remember(&format!("日常琐事-{i}"));
    }
    assert!(mem.compact());
    assert!(mem.notes().iter().any(|n| n.starts_with(SUMMARY_PREFIX)));

    assert!(mem.forget("海鲜过敏"));
    assert!(!mem.notes().iter().any(|n| n.contains("海鲜过敏")));

    assert!(mem.forget("日常琐事-34"));
    assert!(!mem.notes().iter().any(|n| n.contains("日常琐事-34")));

    assert!(mem.forget(SUMMARY_PREFIX));
    assert!(!mem.notes().iter().any(|n| n.starts_with(SUMMARY_PREFIX)));

    assert!(!mem.forget(""));
    assert!(!mem.forget("完全不存在的关键词"));
}

#[test]
fn repeated_compaction_is_idempotent_and_never_nests_summary_prefix() {
    let mut mem = Memory::default();
    mem.remember("喜欢喝温水");
    for i in 0..50 {
        mem.remember(&format!("零散记事 {i}"));
    }

    assert!(mem.compact());
    assert!(mem.notes().len() <= COMPACT_SOFT_CAP);
    let snapshot = mem.notes().to_vec();

    // 连续多次再次压缩应为幂等空操作，不产生嵌套摘要套娃。
    assert!(!mem.compact());
    assert!(!mem.compact());
    assert_eq!(mem.notes(), snapshot.as_slice());

    // 再追加一批并压缩，依然不会出现双层摘要前缀。
    for i in 50..85 {
        mem.remember(&format!("零散记事 {i}"));
    }
    mem.compact();
    let double_prefix = format!("{SUMMARY_PREFIX}{SUMMARY_PREFIX}");
    for note in mem.notes() {
        assert!(!note.contains(&double_prefix), "摘要不得嵌套套娃：{note}");
        assert!(
            note.matches(SUMMARY_PREFIX).count() <= 1,
            "单条摘要只允许出现一次前缀：{note}"
        );
    }
}
