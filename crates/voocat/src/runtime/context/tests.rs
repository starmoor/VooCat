//! 提示词拼装、人设读取与窗口标题隐私边界单元测试。

use super::*;

#[test]
fn persona_file_is_read_or_reported() {
    let dir = std::env::temp_dir().join(format!("voocat-persona-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("persona.toml");
    // 没有文件：默认人设，不报警。
    let (persona, warning) = load_persona(&path);
    assert_eq!(persona.name, "团子");
    assert!(warning.is_none());
    std::fs::write(&path, "name = \"咪咪\"\ntraits = \"高冷\"\n").unwrap();
    let (persona, warning) = load_persona(&path);
    assert_eq!(persona.name, "咪咪");
    assert_eq!(persona.traits, "高冷");
    assert!(warning.is_none());
    // 字段写错：默认人设，带一条指名道姓的警告。
    std::fs::write(&path, "nam = \"咪咪\"\n").unwrap();
    let (persona, warning) = load_persona(&path);
    assert_eq!(persona.name, "团子");
    assert!(
        warning
            .as_deref()
            .unwrap_or_default()
            .contains("persona.toml")
    );
    // 目录放在文件的位置上算读不出来，不是不存在。
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let (_, warning) = load_persona(&path);
    assert!(warning.is_some(), "读失败要报出来，不能当成没写");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn behavior_text_never_repeats_leading_zhengzai() {
    for behavior in Behavior::ALL {
        let text = behavior_text(behavior);
        assert!(
            !text.starts_with("正在"),
            "{behavior:?} 文案会与前缀拼出重复：{text}"
        );
    }
}

#[test]
fn clock_and_day_part() {
    assert_eq!(clock(LocalTime(9 * 3600 + 5 * 60)), "09:05");
    assert_eq!(day_part(LocalTime(3 * 3600)), "深夜");
    assert_eq!(day_part(LocalTime(12 * 3600)), "中午");
}

#[test]
fn situation_mentions_reason_and_fallback() {
    let text = situation(
        &Reason::Returned {
            minutes: 95,
            back: Back::Long,
        },
        "回来啦",
    );
    assert!(text.contains("95"));
    assert!(text.contains("回来啦"));
}

#[test]
fn situation_names_the_meal_and_survives_an_empty_rule_line() {
    let lunch = situation(
        &Reason::Returned {
            minutes: 60,
            back: Back::Lunch,
        },
        "",
    );
    assert!(lunch.contains("午饭时段"), "{lunch}");
    // 规则版没有话时不提它原本会说什么，免得模型对着一个空引号发挥。
    assert!(!lunch.contains("规则版"), "{lunch}");
    let petted = situation(
        &Reason::Petted {
            action: Action::Pet,
        },
        "呼噜呼噜",
    );
    assert!(
        petted.contains("摸了摸你") && petted.contains("规则版原本会说「呼噜呼噜」"),
        "{petted}"
    );
}

#[test]
fn situation_tells_the_model_what_a_reminder_is_about() {
    let text = situation(&Reason::Reminder { id: "r123".into() }, "该看看远处了");
    assert!(text.contains("该看看远处了"));
}

#[test]
fn system_prompt_contains_identity_and_needs() {
    let work = whisker_core::geom::Rect::new(0, 0, 1920, 1040);
    let w = World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        work,
        1,
    );
    let memory = Memory {
        notes: vec!["主人爱喝咖啡".into()],
    };
    let text = system_prompt(
        &w,
        &memory,
        &Persona::default(),
        ChatTone::default(),
        LocalTime(13 * 3600),
        &[],
        "",
    );
    assert!(text.contains("团子"));
    assert!(text.contains("13:00"));
    assert!(text.contains("主人爱喝咖啡"));
    assert!(text.contains("48"));
}

#[test]
fn the_prompt_names_the_app_but_never_the_window_title() {
    // 隐私边界：发出去的只有软件名与类目。标题常带着文件名、人名、邮件主题，只留在本机。
    let mut w = World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    );
    let title = "张三-体检报告-2026.pdf 与 李四 的邮件";
    w.handle(whisker_core::event::Event::Focus {
        exe: "浏览器".into(),
        title: title.into(),
        category: whisker_core::apps::Category::Browser,
        pid: 1,
        rect: None,
        now: whisker_core::time::UnixMs(0),
    });
    let text = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        ChatTone::default(),
        LocalTime(13 * 3600),
        &[],
        "",
    );
    // 软件名与类目在，测试才有意义。
    assert!(text.contains("正在用 浏览器"), "{text}");
    assert!(text.contains("浏览网页"), "{text}");
    for secret in ["体检报告", "张三", "李四", ".pdf", "邮件"] {
        assert!(
            !text.contains(secret),
            "标题里的 {secret} 进了提示词：{text}"
        );
    }
    // 说话意图的情境里也只有原因与规则版的话，没有标题。
    let said = situation(
        &Reason::Returned {
            minutes: 5,
            back: Back::Short,
        },
        "回来啦",
    );
    assert!(said.contains("回来啦") && !said.contains("体检报告"));
}

#[test]
fn system_prompt_reflects_breed_age_personality_tone_and_affect() {
    let mut w = World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    );
    let mut snap = w.snapshot();
    snap.breed = whisker_core::stats::Breed::Ragdoll;
    snap.age_months = 18.0;
    w.restore(snap);
    w.apply_affect_impulse(whisker_core::affect::AffectChannel::Joy, 0.55);

    let tone = ChatTone {
        clinginess: 85,
        tsundere: 75,
        chattiness: 50,
    };
    let text = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        tone,
        LocalTime(14 * 3600),
        &[],
        "",
    );
    assert!(text.contains("1岁半的布偶猫"), "{text}");
    assert!(text.contains("你的性格底色："), "{text}");
    assert!(text.contains("瞬时情绪：开心（喜悦 0.55）"), "{text}");
    assert!(text.contains("温柔粘人"), "{text}");
    assert!(text.contains("傲娇"), "{text}");
    assert!(text.contains("傲娇口是心非"), "{text}");
    assert!(text.contains("react_mood(joy)"), "{text}");
    assert!(text.contains("react_mood"), "{text}");

    let neutral = system_prompt(
        &w,
        &Memory::default(),
        &Persona::default(),
        ChatTone::default(),
        LocalTime(14 * 3600),
        &[],
        "",
    );
    assert!(!neutral.contains("傲娇口是心非"), "{neutral}");
}

mod prompt_sections;
