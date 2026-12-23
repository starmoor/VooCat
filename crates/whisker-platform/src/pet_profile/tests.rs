//! 「我的猫咪」档案文案换算、校验、成就徽章与里程碑口头禅单元测试。

use super::*;

#[test]
fn maps_body_shape_and_age_stage() {
    for (w, label) in [
        (22.0, "偏瘦苗条"),
        (50.0, "匀称轻盈"),
        (72.0, "圆润软糯"),
        (88.0, "胖乎乎毛团"),
    ] {
        assert_eq!(body_shape_label(w), label);
    }
    for (m, label) in [
        (4.0, "小奶猫"),
        (9.0, "少年猫"),
        (18.0, "成年猫"),
        (96.0, "资深老猫"),
    ] {
        assert_eq!(age_stage_label(m), label);
    }
    assert!(format_age_with_stage(14.0).contains("成年猫"));
}

#[test]
fn formats_mood_and_intimacy_milestones() {
    let calm = mood_summary(0.2, Affect::default());
    assert_eq!(calm, "平静 · 安稳放松");
    let happy = mood_summary(
        0.7,
        Affect {
            joy: 0.8,
            fear: 0.0,
            anger: 0.0,
        },
    );
    assert_eq!(happy, "开心 · 状态很舒展");
    for (d, h, label) in [
        (1, 50.0, "初来乍到"),
        (4, 50.0, "渐渐亲近"),
        (10, 60.0, "熟络伙伴"),
        (35, 60.0, "铁杆搭子"),
        (120, 60.0, "百年老友"),
    ] {
        assert_eq!(intimacy_milestone(d, h).0, label);
    }
}

#[test]
fn validates_age_months_and_memory_input() {
    assert_eq!(
        (parse_age_months("12"), parse_age_months(" 6.5 ")),
        (Ok(12.0), Ok(6.5))
    );
    for bad in ["", "abc", "1", "361", "NaN"] {
        assert!(parse_age_months(bad).is_err());
    }
    assert!(normalize_memory_input("   \n\t ").is_err());
    assert_eq!(
        normalize_memory_input("  喜欢喝\n美式  咖啡 "),
        Ok("喜欢喝 美式 咖啡".into())
    );
    assert_eq!(
        normalize_memory_input(&"猫".repeat(120))
            .unwrap()
            .chars()
            .count(),
        80
    );
}

#[test]
fn derives_achievement_badges_and_parses_personality_traits() {
    let empty_ms = MilestoneSnapshot::default();
    let starter = derive_achievement_badges(1, 50.0, 0, false, empty_ms);
    assert_eq!(starter, vec!["初遇同行"]);
    assert!(format_badges_summary(&starter).contains("已解锁 1 枚"));
    assert!(format_badges_summary(&[]).contains("尚未解锁"));

    let full_ms = MilestoneSnapshot {
        laser_catches: 2,
        peek_box_swats: 1,
        treats_fed: 3,
        yarn_bats: 1,
        purr_sessions: 1,
        sunbath_sessions: 1,
        scratch_sessions: 1,
        pomodoro_completed: 2,
        drink_checkins: 2,
        todo_clears: 1,
    };
    let veteran = derive_achievement_badges(35, 85.0, 4, true, full_ms);
    for expected in [
        "初遇同行",
        "七日相伴",
        "满月挚友",
        "记忆收藏家",
        "专注搭子",
        "心意相通",
        "追逐猎手",
        "纸箱特工",
        "零食鉴赏家",
        "毛线球大师",
        "呼噜发动机",
        "暖阳打盹王",
        "抓板解压官",
        "番茄达人",
        "补水达人",
        "清单一扫光",
    ] {
        assert!(veteran.iter().any(|b| b == expected), "{veteran:?}");
    }

    assert_eq!(parse_personality_trait(" 75 ", "粘人度"), Ok(75));
    assert_eq!(parse_personality_trait("0", "傲娇度"), Ok(0));
    assert_eq!(parse_personality_trait("100", "话痨度"), Ok(100));
    assert!(parse_personality_trait("", "粘人度").is_err());
    assert!(parse_personality_trait("101", "傲娇度").is_err());
    assert!(parse_personality_trait("-1", "话痨度").is_err());

    // 桌面小花盆「绿植小园丁」徽章（>= 3 次解锁且不重复追加）。
    assert_eq!(plant_gardener_badge(0), None);
    assert_eq!(plant_gardener_badge(2), None);
    assert_eq!(plant_gardener_badge(3), Some("绿植小园丁"));
    let mut plant_badges = vec!["初遇同行".to_string()];
    extend_badges_with_plant(&mut plant_badges, 2);
    assert_eq!(plant_badges, vec!["初遇同行"]);
    extend_badges_with_plant(&mut plant_badges, 3);
    extend_badges_with_plant(&mut plant_badges, 8);
    assert_eq!(plant_badges, vec!["初遇同行", "绿植小园丁"]);
}

#[test]
fn dialog_opener_override_round_trips() {
    let view = PetProfileView {
        name: "橘橘".into(),
        breed: Breed::OrangeTabby,
        age_months: 12.0,
        body_shape: "匀称轻盈".into(),
        personality_label: "温顺黏人".into(),
        mood_summary: "平静 · 安稳放松".into(),
        affect: Affect::default(),
        companion_days: 5,
        intimacy_stage: "渐渐亲近".into(),
        intimacy_note: "愿意主动凑过来蹭一蹭屏幕".into(),
        today_summary: "今天一起安静待了 45 分钟".into(),
        pedometer_summary: format_pedometer_summary(128, 3),
        focus_week_bar: "近7天 ··▂▄▆█▂（5天/170分）".into(),
        mood_week_bar: "近7天心情：···✨😌☕☀️".into(),
        badges: vec!["初遇同行".into(), "专注搭子".into()],
        personality_clinginess: 65,
        personality_tsundere: 25,
        personality_chattiness: 70,
        memories: vec!["喜欢热拿铁".into()],
    };
    set_dialog_opener(Some(Arc::new(|v| {
        Ok(Some(PetProfilePatch {
            name: format!("{}二号", v.name),
            breed: Breed::Ragdoll,
            age_months: 18.0,
            personality_clinginess: 80,
            personality_tsundere: 15,
            personality_chattiness: 60,
            add_memories: vec!["周末爱睡懒觉".into()],
            remove_memories: v.memories.clone(),
        }))
    })));
    let res = try_open_with_override(&view)
        .expect("已注入覆写回调")
        .expect("回调不应失败")
        .expect("应返回补丁");
    set_dialog_opener(None);
    assert_eq!(res.name, "橘橘二号");
    assert_eq!(res.breed, Breed::Ragdoll);
    assert_eq!(res.age_months, 18.0);
    assert_eq!(res.personality_clinginess, 80);
    assert_eq!(res.personality_tsundere, 15);
    assert_eq!(res.personality_chattiness, 60);
    assert_eq!(res.add_memories, vec!["周末爱睡懒觉"]);
    assert_eq!(res.remove_memories, vec!["喜欢热拿铁"]);
    assert!(try_open_with_override(&view).is_none());
    assert_eq!(
        format_pedometer_summary(128, 3),
        "今日巡逻 128 步 · 跳窗 3 次"
    );
    assert_eq!(format_pedometer_summary(0, 0), "今日巡逻 0 步 · 跳窗 0 次");
}

#[test]
fn derives_milestone_egg_display_states() {
    let empty = derive_milestone_egg_display(MilestoneSnapshot::default(), 0, 0);
    assert_eq!((empty.unlocked_count, empty.total_tiers), (0, 5));
    assert_eq!(empty.section_title(), "专属口头禅（已解锁 0/5）");
    assert!(empty.body_text().contains("尚未解锁"));
    assert!(empty.next_hint.as_deref().unwrap_or("").contains("番茄钟"));
    let p_ms = MilestoneSnapshot {
        pomodoro_completed: 1,
        todo_clears: 1,
        ..Default::default()
    };
    let partial = derive_milestone_egg_display(p_ms, 150, 2);
    assert_eq!(partial.unlocked_count, 3);
    assert!(partial.body_text().contains("专注达人") && partial.body_text().contains("桌面漫步王"));
    let f_ms = MilestoneSnapshot {
        pomodoro_completed: 2,
        drink_checkins: 3,
        todo_clears: 1,
        ..Default::default()
    };
    let full = derive_milestone_egg_display(f_ms, 120, 5);
    assert_eq!((full.unlocked_count, full.next_hint), (5, None));
    let prof = derive_milestone_egg_display_from_profile(
        &["番茄达人".into(), "绿植小园丁".into()],
        "今日巡逻 128 步 · 跳窗 2 次",
    );
    assert_eq!(prof.unlocked_count, 3);
    assert!(prof.body_text().contains("绿植小园丁"));
}

#[test]
fn validates_profile_patch_roundtrip_and_rejects_bad_inputs() {
    let ok = validate_profile_patch(
        " 橘橘 ",
        0,
        "12.5",
        "80",
        "20",
        "65",
        vec!["爱晒太阳".into()],
        vec!["旧记忆".into()],
    )
    .expect("合法输入应通过校验");
    assert_eq!(ok.name, "橘橘");
    assert_eq!(ok.age_months, 12.5);
    assert_eq!(
        (
            ok.personality_clinginess,
            ok.personality_tsundere,
            ok.personality_chattiness
        ),
        (80, 20, 65)
    );
    assert_eq!(ok.add_memories, vec!["爱晒太阳"]);
    assert_eq!(ok.remove_memories, vec!["旧记忆"]);

    assert!(validate_profile_patch("  ", 0, "12", "50", "50", "50", vec![], vec![]).is_err());
    assert!(validate_profile_patch("橘橘", 0, "1", "50", "50", "50", vec![], vec![]).is_err());
    assert!(validate_profile_patch("橘橘", 0, "12", "101", "50", "50", vec![], vec![]).is_err());
}
