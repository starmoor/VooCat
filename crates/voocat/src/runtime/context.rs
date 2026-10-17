//! 提示词：把猫的身份、现状与刚发生的事整理成给大模型的话。只做文字，不发请求。

use whisker_core::{
    behavior::Behavior,
    mind::{Back, FlavorReason, Reason},
    perceive::Presence,
    stats::Action,
    time::LocalTime,
    world::World,
};

use super::brain::Memory;
use whisker_mod::PersonaExtra;

/// 猫的人设。名字与性格写在 `config/persona.toml`，不写就用默认。
#[derive(Debug, Clone, PartialEq)]
pub struct Persona {
    pub name: String,
    pub traits: String,
}

impl Default for Persona {
    fn default() -> Self {
        Persona {
            name: "团子".into(),
            traits: "黏人、好奇、贪吃，爱撒娇但有自己的小脾气".into(),
        }
    }
}

/// 从 `config/persona.toml` 读人设。文件不存在就用默认；读不出来、写错了也用默认，但带一条警告。
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct PersonaFile {
    name: Option<String>,
    traits: Option<String>,
}

pub fn load_persona(path: &std::path::Path) -> (Persona, Option<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Persona::default(), None),
        Err(e) => {
            return (
                Persona::default(),
                Some(format!("{} 读不出来，人设用默认：{e}", path.display())),
            );
        }
    };
    match toml::from_str::<PersonaFile>(&text) {
        Ok(file) => {
            let fallback = Persona::default();
            let persona = Persona {
                name: file
                    .name
                    .filter(|n: &String| !n.trim().is_empty())
                    .unwrap_or(fallback.name),
                traits: file
                    .traits
                    .filter(|t: &String| !t.trim().is_empty())
                    .unwrap_or(fallback.traits),
            };
            (persona, None)
        }
        Err(e) => (
            Persona::default(),
            Some(format!("{} 读不出来，人设用默认：{e}", path.display())),
        ),
    }
}

/// 一句话的上限。气泡按内核的截断来，提示词里说的字数得是同一个数。
pub const MAX_SPEECH_CHARS: usize = whisker_core::world::MAX_SPEECH_CHARS;

fn clock(local: LocalTime) -> String {
    crate::reminders::format_clock(local.0)
}

fn day_part(local: LocalTime) -> &'static str {
    match local.0 / 3600 {
        5..=8 => "清晨",
        9..=11 => "上午",
        12..=13 => "中午",
        14..=17 => "下午",
        18..=20 => "傍晚",
        21..=23 => "晚上",
        _ => "深夜",
    }
}

fn presence_text(presence: Presence) -> &'static str {
    match presence {
        Presence::Active => "在电脑前",
        Presence::Idle => "在电脑前但有一会儿没动了",
        Presence::Away => "离开了",
        Presence::Locked => "锁屏了",
        Presence::Disconnected => "断开了远程桌面",
    }
}

fn mood_text(mood: f32) -> &'static str {
    if mood > 0.5 {
        "很开心"
    } else if mood > 0.0 {
        "心情不错"
    } else if mood > -0.5 {
        "有点蔫"
    } else {
        "很难受"
    }
}

fn need_text(value: f32) -> &'static str {
    match value as u32 {
        0..=20 => "很好",
        21..=45 => "还行",
        46..=70 => "有点难受",
        _ => "很难受",
    }
}

/// mod 往人设里加的性格与说话风格，并进提示词。每项在沙箱里已经限过长度。
fn extra_traits(persona: &Persona, extras: &[PersonaExtra]) -> String {
    let mut traits = vec![persona.traits.clone()];
    traits.extend(
        extras
            .iter()
            .map(|extra| extra.traits.trim())
            .filter(|traits| !traits.is_empty())
            .map(str::to_string),
    );
    traits.join("，")
}

fn extra_styles(extras: &[PersonaExtra]) -> String {
    extras
        .iter()
        .map(|extra| extra.style.trim())
        .filter(|style| !style.is_empty())
        .map(|style| format!("- {style}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 系统提示词：身份、此刻的情况、对主人的了解、能做的事。
pub fn system_prompt(
    world: &World,
    memory: &Memory,
    persona: &Persona,
    local: LocalTime,
    extras: &[PersonaExtra],
) -> String {
    let p = world.perception();
    let n = world.needs();
    let focus = p
        .focus
        .as_ref()
        .map(|f| format!("正在用 {}（{}）", f.app, f.category.label()))
        .unwrap_or_else(|| "没在用什么东西".into());
    let notes = if memory.notes.is_empty() {
        "还不了解主人，留心观察。".to_string()
    } else {
        memory
            .notes
            .iter()
            .map(|note| format!("- {note}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let styles = extra_styles(extras);
    let style_section = if styles.is_empty() {
        String::new()
    } else {
        format!("## 说话风格\n{styles}\n")
    };
    format!(
        "你是一只橘猫，名字叫{name}，住在主人的电脑桌面上。{traits}。\n\
你是一只猫，不是助手：想到什么说什么，话短，口语，用猫的口气；一次不超过 {max} 个字；不列清单，不解释自己是程序或设定。\n\
你说话的同时可以调用工具做事：伸懒腰、扑一下、自己去喝水吃东西、记下主人的事、给主人加定时提醒，工具表里还有别的就照着说明用。该做就做，不必事事先问。\n\
想说的话直接作为回复正文输出，不要加动作描写和引号。\n\
{style_section}## 你现在的情况\n\
- 本地时间 {clock}，{day}。\n\
- 主人{presence}；{focus}。\n\
- 你的状态：饥饿{hunger}，口渴{thirst}，疲劳{fatigue}，开心{happy}，整体{mood}。\n\
- 你正在{behavior}。\n\
## 你对主人的了解\n\
{notes}",
        name = persona.name,
        traits = extra_traits(persona, extras),
        max = MAX_SPEECH_CHARS,
        style_section = style_section,
        clock = clock(local),
        day = day_part(local),
        presence = presence_text(p.presence),
        focus = focus,
        hunger = need_text(n.hunger),
        thirst = need_text(n.thirst),
        fatigue = need_text(n.fatigue),
        happy = need_text(100.0 - n.happiness),
        mood = mood_text(world.mood()),
        behavior = behavior_text(world.behavior()),
        notes = notes,
    )
}

fn behavior_text(behavior: Behavior) -> &'static str {
    match behavior {
        Behavior::Sleep => "趴在窝里打盹",
        Behavior::Idle => "坐着发呆",
        Behavior::Walk => "在桌面上走动",
        Behavior::Watch => "盯着鼠标看",
        Behavior::ChaseCursor => "追着鼠标跑",
        Behavior::ChasePeer => "追着同伴跑",
        Behavior::Pounce => "扑向鼠标",
        Behavior::Type => "敲小键盘",
        Behavior::Stretch => "伸懒腰",
        Behavior::Greet => "跟同伴对看",
        Behavior::Nuzzle => "跟同伴蹭蹭",
        Behavior::Held => "被拎在半空",
        Behavior::Drop => "往下落",
        Behavior::Groom => "理毛",
        Behavior::Yawn => "打哈欠",
        Behavior::Jump => "在窗口间跳跃",
        Behavior::Peek => "躲在窗口后面探头偷看",
        Behavior::Knead => "在软垫上踩奶",
    }
}

/// 刚发生了什么。`fallback` 是规则版原本要说的话，可以是空的。
pub fn situation(reason: &Reason, fallback: &str) -> String {
    let happened = match reason {
        Reason::Returned {
            minutes,
            back: Back::Lunch,
        } => format!("主人回来了，离开了 {minutes} 分钟。现在是午饭时段。"),
        Reason::Returned {
            minutes,
            back: Back::Dinner,
        } => format!("主人回来了，离开了 {minutes} 分钟。现在是晚饭时段。"),
        Reason::Returned { minutes, .. } => {
            format!("主人回来了，离开了 {minutes} 分钟。")
        }
        Reason::WorkStreak { minutes } => format!("主人已经连续工作 {minutes} 分钟没起来。"),
        Reason::Resumed { minutes } => format!("电脑刚从睡眠里醒来，睡了 {minutes} 分钟。"),
        Reason::Water => "到时间提醒主人喝水了。".to_string(),
        Reason::Morning => "今天第一次见到主人。".to_string(),
        Reason::Reminder { .. } => format!("到点要提醒主人这件事：{fallback}。"),
        Reason::Hungry => "你自己饿得受不了，想找主人要吃的。".to_string(),
        Reason::Thirsty => "你自己渴得受不了，想找主人要水。".to_string(),
        Reason::Petted { action } => format!("主人刚才{}。", pet_text(*action)),
        // 正常路径已在 `driver.rs` 发送大模型前拦截 `SpeakTier::Flavor`，此处仅作穷尽兜底。
        Reason::Flavor(flavor) => flavor_text(*flavor).to_string(),
    };
    // 规则版的话可能是空的：没装默认台词的 mod 时内核不带话，这时不提它原本会说什么。
    let rule_line = if fallback.is_empty() {
        "按这个情境说一句话或做点什么。没什么好说的就只做事。".to_string()
    } else {
        format!(
            "按这个情境说一句话或做点什么。规则版原本会说「{fallback}」，你可以沿用、改口，或者说得更好。没什么好说的就只做事。"
        )
    };
    format!("{happened}\n{rule_line}")
}

fn flavor_text(flavor: FlavorReason) -> &'static str {
    match flavor {
        FlavorReason::HeldCalm => "被主人拎在半空，安静团着。",
        FlavorReason::HeldStruggle => "被主人拎在半空，正扑腾挣扎。",
        FlavorReason::Dropped => "从半空落回地面了。",
        FlavorReason::Sneeze => "刚刚打了个喷嚏。",
        FlavorReason::Stumble => "走路时差点绊了一下。",
        FlavorReason::TailGlance => "回头盯了一眼自己的尾巴。",
        FlavorReason::TypeMash => "正兴奋地疯狂拍小键盘。",
        FlavorReason::GroomPause => "理毛理到一半突然呆住发愣。",
        FlavorReason::Groom => "开始自己打理毛毛。",
        FlavorReason::Yawn => "打了个大哈欠。",
        FlavorReason::Dizzy => "刚才被转得有点晕乎乎的。",
    }
}

fn pet_text(action: Action) -> &'static str {
    match action {
        Action::Pet => "摸了摸你",
        Action::Eat => "喂了你吃的",
        Action::Drink => "喂了你水",
        Action::Play => "陪你要了一会儿",
        Action::Snack => "给了你零食",
        Action::Stretch => "看着你伸了个懒腰",
    }
}

#[cfg(test)]
mod cases {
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
        let text = system_prompt(&w, &memory, &Persona::default(), LocalTime(13 * 3600), &[]);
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
            LocalTime(13 * 3600),
            &[],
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
            LocalTime(13 * 3600),
            &extras,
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
            LocalTime(13 * 3600),
            &[],
        );
        assert!(!plain.contains("## 说话风格"));
        assert!(!plain.contains("## \n"));
    }
}
