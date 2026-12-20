//! 系统提示词中的 mod 人设补充、记忆分级预算与提醒摘要注入单元测试。

use super::*;

#[test]
fn mod_persona_extras_are_folded_into_the_prompt() {
    let w = World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    );
    let extras = [
        PersonaExtra {
            traits: "夜深了会犯困".into(),
            style: String::new(),
        },
        PersonaExtra {
            traits: String::new(),
            style: "说话客气，多用请和谢谢".into(),
        },
    ];
    let text = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        ChatTone::default(),
        LocalTime(13 * 3600),
        &extras,
        "",
    );
    // 性格并进原来那一句，风格单起一节。空的不留痕迹。
    assert!(
        text.contains("黏人、好奇、贪吃，爱撒娇但有自己的小脾气，夜深了会犯困。"),
        "{text}"
    );
    assert!(
        text.contains("## 说话风格\n- 说话客气，多用请和谢谢\n"),
        "{text}"
    );
    assert!(!text.contains("，，"));
    let plain = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        ChatTone::default(),
        LocalTime(13 * 3600),
        &[],
        "",
    );
    assert!(!plain.contains("## 说话风格"));
    assert!(!plain.contains("## \n"));
    assert!(plain.contains("## 你对主人的了解\n还不了解主人，留心观察。"));
}

#[test]
fn system_prompt_orders_memory_by_tier_and_respects_budget() {
    let w = World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    );
    let summary_note = format!("{}上周三连续整理了归档目录", Memory::SUMMARY_TAG);
    let routine_note = "今天下午窗外飘了点小雨".to_string();
    let core_note = format!("{}主人叫阿明，对花生严重过敏", Memory::CORE_TAG);
    // 故意按 Summary → Routine → Core 倒序放入，验证系统提示词改为 Core → Routine → Summary。
    let ordered_mem = Memory {
        notes: vec![
            summary_note.clone(),
            routine_note.clone(),
            core_note.clone(),
        ],
    };
    let text = system_prompt(
        &w,
        &ordered_mem,
        &Persona::default(),
        ChatTone::default(),
        LocalTime(13 * 3600),
        &[],
        "",
    );
    let section = text
        .split_once("## 你对主人的了解\n")
        .expect("应包含记忆段落")
        .1;
    let p_core = section.find(&core_note).expect("应保留核心事实");
    let p_routine = section.find(&routine_note).expect("应包含普通记录");
    let p_summary = section.find(&summary_note).expect("应包含周期摘要");
    assert!(p_core < p_routine && p_routine < p_summary, "{section}");

    // 超长记忆列表下必须遵守 PROMPT_CHAR_BUDGET，且绝不丢失核心事实。
    let core_a = format!("{}主人称呼为阿明", Memory::CORE_TAG);
    let core_b = "主人对海鲜和坚果过敏".to_string();
    let mut notes = vec![format!(
        "{}很早以前的周期记录汇总内容占位符",
        Memory::SUMMARY_TAG
    )];
    for i in 0..80 {
        notes.push(format!(
            "第{i:03}条日常观察记录：在桌面附近停留并观察屏幕变化"
        ));
    }
    notes.push(core_a.clone());
    notes.push(core_b.clone());
    let big_text = system_prompt(
        &w,
        &Memory { notes },
        &Persona::default(),
        ChatTone::default(),
        LocalTime(13 * 3600),
        &[],
        "",
    );
    let big_section = big_text
        .split_once("## 你对主人的了解\n")
        .expect("应包含记忆段落")
        .1;
    assert!(
        big_section.chars().count() <= Memory::PROMPT_BUDGET,
        "记忆段超出预算：{} > {}",
        big_section.chars().count(),
        Memory::PROMPT_BUDGET
    );
    assert!(big_section.contains(&core_a), "{big_section}");
    assert!(big_section.contains(&core_b), "{big_section}");
}

#[test]
fn format_reminders_summary_filters_caps_and_injects_into_prompt() {
    let offset = 8 * 3600;
    // 2026-12-18 10:00:00 +08:00。
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let now_ms = (day * 86_400 + 2 * 3600) * 1_000;
    assert_eq!(format_reminders_summary(&[], now_ms, offset, 8), "");

    let mut disabled = ReminderEntry::new_daily("r-off".into(), "勿显".into(), "08:00".into());
    disabled.enabled = false;
    let done = ReminderEntry::new_once(
        "r-done".into(),
        "已完成".into(),
        now_ms,
        "10:00".into(),
        true,
    );
    let mut entries = vec![
        disabled,
        done,
        ReminderEntry::new_daily("r1".into(), "站会".into(), "09:30".into())
            .with_weekdays(Some(vec![1, 2, 3, 4, 5])),
        ReminderEntry::new_once(
            "r2".into(),
            "开会".into(),
            now_ms + 30 * 60_000,
            "10:30".into(),
            false,
        ),
    ];
    assert_eq!(format_reminders_summary(&entries, now_ms, offset, 0), "");
    let small = format_reminders_summary(&entries, now_ms, offset, REMINDERS_SUMMARY_LIMIT);
    assert!(small.contains("[r1] 工作日 09:30 站会"), "{small}");
    assert!(small.contains("[r2] 今天 10:30 开会"), "{small}");
    assert!(
        !small.contains("r-off") && !small.contains("r-done"),
        "{small}"
    );
    assert!(!small.contains("等共"), "{small}");

    for i in 3..=10 {
        entries.push(ReminderEntry::new_interval(
            format!("r{i}"),
            format!("喝水{i}"),
            30 * 60_000,
            None,
            None,
        ));
    }
    let capped = format_reminders_summary(&entries, now_ms, offset, REMINDERS_SUMMARY_LIMIT);
    assert!(capped.contains("[r8] 每30分钟 喝水8"), "{capped}");
    assert!(!capped.contains("[r9]"), "{capped}");
    assert!(capped.contains("等共 10 条"), "{capped}");

    let w = World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    );
    let plain = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        ChatTone::default(),
        LocalTime(36_000),
        &[],
        "",
    );
    assert!(!plain.contains("当前有效提醒"), "{plain}");
    let with_rem = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        ChatTone::default(),
        LocalTime(36_000),
        &[],
        &small,
    );
    assert_eq!(with_rem, format!("{plain}\n## 当前有效提醒\n{small}"));
}
