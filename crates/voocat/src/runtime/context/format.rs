//! 运行时系统提示词的状态、时段、行为、互动与短事件中文文案映射。

use whisker_core::{
    affect::Affect,
    behavior::Behavior,
    mind::FlavorReason,
    perceive::Presence,
    stats::{Action, CapabilityView, bonding::TrustState},
    time::LocalTime,
};
use whisker_mod::PersonaExtra;

use super::{ChatTone, Persona};

pub(super) fn clock(local: LocalTime) -> String {
    crate::reminders::format_clock(local.0)
}

pub(super) fn day_part(local: LocalTime) -> &'static str {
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

pub(super) fn presence_text(presence: Presence) -> &'static str {
    match presence {
        Presence::Active => "在电脑前",
        Presence::Idle => "在电脑前但有一会儿没动了",
        Presence::Away => "离开了",
        Presence::Locked => "锁屏了",
        Presence::Disconnected => "断开了远程桌面",
    }
}

pub(super) fn mood_text(mood: f32) -> &'static str {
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

/// 将三元瞬时情绪格式化为给大模型的简短中文描述（如「开心（喜悦 0.65）」或「平静」）。
pub(super) fn affect_text(affect: Affect) -> String {
    let label = affect.label();
    let mut parts = Vec::new();
    if affect.joy >= 0.15 {
        parts.push(format!("喜悦 {:.2}", affect.joy));
    }
    if affect.fear >= 0.15 {
        parts.push(format!("受惊 {:.2}", affect.fear));
    }
    if affect.anger >= 0.15 {
        parts.push(format!("炸毛 {:.2}", affect.anger));
    }
    if parts.is_empty() {
        label.to_string()
    } else {
        format!("{label}（{}）", parts.join("、"))
    }
}

/// 基于 `CapabilityView` 与 `TrustState` 组装 25–40 中文字的自然语言气质/状态摘要（严禁暴露任何裸浮点数值）。
pub fn bio_temperament_summary(cap: &CapabilityView, trust: &TrustState) -> String {
    let lively_clause = if cap.effective_lively >= 68.0 {
        "精力充沛爱折腾"
    } else if cap.effective_lively >= 42.0 {
        "状态舒展很惬意"
    } else {
        "慵懒发沉爱打盹"
    };

    let demeanor_clause = if cap.overstimulated {
        "眼下有点被撸烦想独处"
    } else if cap.effective_softness >= 62.0 {
        "性子软糯爱贴贴撒娇"
    } else if cap.effective_softness <= 38.0 {
        "性子硬朗带点小倔强"
    } else {
        "性子温润不黏不疏离"
    };

    let trust_val = trust.value();
    let trust_clause = if trust_val >= 78.0 {
        "对主人极度信赖肯安心露肚皮"
    } else if trust_val >= 55.0 {
        "对主人熟悉亲近愿多靠一会儿"
    } else if trust_val >= 30.0 {
        "对主人温和试探仍留半分戒心"
    } else {
        "对主人尚有防备护着敏感边界"
    };

    format!("{lively_clause}，{demeanor_clause}，{trust_clause}。")
}

pub(super) fn need_text(value: f32) -> &'static str {
    match value as u32 {
        0..=20 => "很好",
        21..=45 => "还行",
        46..=70 => "有点难受",
        _ => "很难受",
    }
}

/// mod 往人设里加的性格与说话风格，并进提示词。每项在沙箱里已经限过长度。
pub(super) fn extra_traits(persona: &Persona, extras: &[PersonaExtra]) -> String {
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

pub(super) fn extra_styles(tone: ChatTone, extras: &[PersonaExtra]) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(cue) = tone.tone_cue() {
        lines.push(format!("- {cue}"));
    }
    if let Some(tsundere_cue) = tone.tsundere_mood_cue() {
        lines.push(format!("- {tsundere_cue}"));
    }
    lines.extend(
        extras
            .iter()
            .map(|extra| extra.style.trim())
            .filter(|style| !style.is_empty())
            .map(|style| format!("- {style}")),
    );
    lines.join("\n")
}

pub(super) fn behavior_text(behavior: Behavior) -> &'static str {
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

pub(super) fn flavor_text(flavor: FlavorReason) -> &'static str {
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

pub(super) fn pet_text(action: Action) -> &'static str {
    match action {
        Action::Pet => "摸了摸你",
        Action::Eat => "喂了你吃的",
        Action::Drink => "喂了你水",
        Action::Play => "陪你要了一会儿",
        Action::Snack => "给了你零食",
        Action::Stretch => "看着你伸了个懒腰",
    }
}
