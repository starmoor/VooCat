//! 情绪感知主动闲聊触发器：长冷却平静间隙结合今日专注小结、三元情绪与显式记忆发起暖心闲聊，支持异步大模型润色与离线优雅降级。

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use whisker_core::{
    affect::Affect,
    behavior::{Behavior, SpeechKind},
    mind::Reason,
    time::{MonoMs, local_parts},
};

use super::*;

/// 情绪感知主动闲聊默认冷却时长（毫秒，45 分钟；供离线单测基线校验）。
#[cfg(test)]
pub(in crate::runtime) const MOOD_CHAT_COOLDOWN_MS: u64 = 45 * 60 * 1_000;
/// 闲聊气泡默认展示时长（毫秒）。
const MOOD_CHAT_BUBBLE_MS: u64 = 5_800;

/// 一次情绪感知主动闲聊触发结果（供日志与单元测试观测）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct MoodChatOutcome {
    pub spoken: String,
    pub dispatched_llm: bool,
    pub memory_used: Option<String>,
}

fn mood_chat_last() -> &'static Mutex<HashMap<String, MonoMs>> {
    static LAST: OnceLock<Mutex<HashMap<String, MonoMs>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(HashMap::new()))
}

impl App {
    /// 周期检查是否满足长冷却和平静间隙条件，自动触发一次情绪感知暖心闲聊。
    pub(super) fn poll_mood_chat(&mut self) {
        let now = self.clock.mono();
        let _ = self.poll_mood_chat_at(now);
    }

    /// 按给定单调时刻执行一次情绪感知主动闲聊判定：满足冷却与平静间隙时发气泡，大模型可用时异步润色，离线优雅降级。
    pub(in crate::runtime) fn poll_mood_chat_at(&mut self, now: MonoMs) -> Option<MoodChatOutcome> {
        if !self.mood_chat_allowed(now) {
            return None;
        }
        let cooldown_ms = mood_chat_cooldown_ms(self.settings.personality_chattiness);
        {
            let map = mood_chat_last().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(&prev) = map.get(&self.id) {
                if now.0.saturating_sub(prev.0) < cooldown_ms {
                    return None;
                }
            } else if now.0 < cooldown_ms {
                return None;
            }
        }

        let offset = self.local_offset(now);
        let (_, local_time) = local_parts(self.clock.unix(), offset);
        let local_hour = (local_time.0 / 3600).min(23) as u8;
        let affect = self.world.affect();
        let mood = self.world.mood();
        let today_summary = self.today_review_headline(now);
        let top_memory = self.pick_highlight_memory();
        let clinginess = self.settings.personality_clinginess;
        let tsundere = self.settings.personality_tsundere;
        let chattiness = self.settings.personality_chattiness;
        let fallback = compose_offline_mood_chat_with_personality(
            affect,
            mood,
            local_hour,
            &today_summary,
            top_memory.as_deref(),
            clinginess,
            tsundere,
            chattiness,
        );
        let llm_fallback = match personality_tone_cue(clinginess, tsundere, chattiness) {
            Some(cue) => format!("{fallback}（{cue}）"),
            None => fallback.clone(),
        };

        self.world.say_with_kind(
            fallback.clone(),
            SpeechKind::Passive,
            now,
            MOOD_CHAT_BUBBLE_MS,
        );
        let dispatched_llm = if let Some(brain) = self.brain.as_mut() {
            brain.ask(
                &self.world,
                local_time,
                brain::Ask::React {
                    reason: Reason::Water,
                    fallback: llm_fallback,
                    ms: MOOD_CHAT_BUBBLE_MS,
                },
            )
        } else {
            false
        };
        {
            let mut map = mood_chat_last().lock().unwrap_or_else(|e| e.into_inner());
            map.insert(self.id.clone(), now);
        }
        self.logger.info(
            "mood_chat",
            &format!("触发情绪感知主动闲聊（llm={dispatched_llm}）：{fallback}"),
        );
        Some(MoodChatOutcome {
            spoken: fallback,
            dispatched_llm,
            memory_used: top_memory,
        })
    }

    fn mood_chat_allowed(&self, now: MonoMs) -> bool {
        !self.quick_chat_blocked()
            && !self.world.care_quiet_gates().is_quiet()
            && self.active_reminder.is_none()
            && !self.has_ack_required_bubble(now)
            && self.world.speech(now).is_none()
            && self.world.behavior() != Behavior::Sleep
            && !self.world.behavior().is_physical()
    }

    fn pick_highlight_memory(&self) -> Option<String> {
        let memory = match self.brain.as_ref() {
            Some(brain) => &brain.memory,
            None => &self.memory_without_brain,
        };
        let raw = memory
            .notes
            .iter()
            .find(|n| brain::Memory::tier_of(n) == brain::MemoryTier::Core)
            .or_else(|| memory.notes.first())?;
        let clean = raw.strip_prefix("[核心] ").unwrap_or(raw).trim();
        (!clean.is_empty()).then(|| clean.to_string())
    }

    #[cfg(test)]
    pub(in crate::runtime) fn reset_mood_chat_state(&self) {
        let mut map = mood_chat_last().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&self.id);
    }
}

/// 按话痨度（`0..=100`）实时调制主动闲聊冷却时长：默认 50 对应 45 分钟，越高越活跃（最短 25 分钟），越低越安静（最长 65 分钟）。
pub(in crate::runtime) const fn mood_chat_cooldown_ms(chattiness: u8) -> u64 {
    let clamped = if chattiness > 100 { 100 } else { chattiness } as u64;
    let mins = 65 - (clamped * 40) / 100;
    mins * 60 * 1_000
}

/// 按粘人度、傲娇度、话痨度生成给大模型的简短语气提示；三项均在中性区间时返回 `None`。
pub(in crate::runtime) fn personality_tone_cue(
    clinginess: u8,
    tsundere: u8,
    chattiness: u8,
) -> Option<String> {
    let mut cues: Vec<&'static str> = Vec::new();
    if clinginess >= 70 {
        cues.push("温柔粘人、喜欢撒娇亲近");
    } else if clinginess <= 25 {
        cues.push("保持独立克制、不刻意黏人");
    }
    if tsundere >= 65 {
        cues.push("带点口是心非的傲娇感，嘴硬心软");
    }
    if chattiness >= 70 {
        cues.push("活泼健谈、乐于多聊两句");
    } else if chattiness <= 25 {
        cues.push("言简意赅、惜字如金");
    }
    (!cues.is_empty()).then(|| format!("语气偏好：{}", cues.join("；")))
}

/// 离线或未配置大模型时的优雅降级规则句（默认中性性格参数，供离线单测调用）。
#[cfg(test)]
pub(in crate::runtime) fn compose_offline_mood_chat(
    affect: Affect,
    mood: f32,
    local_hour: u8,
    today_summary: &str,
    highlight_memory: Option<&str>,
) -> String {
    compose_offline_mood_chat_with_personality(
        affect,
        mood,
        local_hour,
        today_summary,
        highlight_memory,
        crate::settings::DEFAULT_PERSONALITY_CLINGINESS,
        crate::settings::DEFAULT_PERSONALITY_TSUNDERE,
        crate::settings::DEFAULT_PERSONALITY_CHATTINESS,
    )
}

/// 结合三项性格倾向（粘人度 / 傲娇度 / 话痨度）的离线规则闲聊句生成。
#[allow(clippy::too_many_arguments)]
pub(in crate::runtime) fn compose_offline_mood_chat_with_personality(
    affect: Affect,
    mood: f32,
    local_hour: u8,
    today_summary: &str,
    highlight_memory: Option<&str>,
    clinginess: u8,
    tsundere: u8,
    chattiness: u8,
) -> String {
    let time_lead = match local_hour {
        5..=10 => "早上的光线暖洋洋的，",
        11..=13 => "午间歇一会儿吧，",
        14..=17 => "下午节奏慢一点也没关系，",
        18..=21 => "傍晚收收心，",
        _ => "夜里安静下来了，",
    };
    let mood_line = if affect.anger >= 0.45 {
        "刚刚有点炸毛，深呼吸顺顺毛就好啦。"
    } else if affect.fear >= 0.45 {
        "别太紧绷啦，我乖乖蹲在桌角陪着你。"
    } else if tsundere >= 65 {
        "哼，我才不是特意盯着你，只是顺便提醒你歇会儿。"
    } else if clinginess >= 70 {
        "好想蹭蹭你的手背，忙完记得摸摸我呀喵。"
    } else if chattiness <= 20 {
        "歇会儿，喝口温水。"
    } else if affect.joy >= 0.5 || mood >= 0.72 {
        "今天心情亮晶晶的，和你窝在一起真舒服喵。"
    } else if mood <= 0.35 {
        "累了就靠着歇两分钟，我一直在旁边。"
    } else {
        "忙完这一小段记得喝口温水呀。"
    };
    let tail = if chattiness >= 75 && tsundere < 65 {
        "待会儿有空和我多聊两句嘛！"
    } else {
        ""
    };
    if let Some(mem) = highlight_memory
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 18)
    {
        return format!("{time_lead}忽然想起「{mem}」，{mood_line}{tail}");
    }
    if today_summary.contains("工作") || today_summary.contains("专注") {
        return format!("{time_lead}今天专注得好认真，{mood_line}{tail}");
    }
    format!("{time_lead}{mood_line}{tail}")
}
