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

/// 情绪感知主动闲聊最短冷却时长（毫秒，45 分钟）。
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
        {
            let map = mood_chat_last().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(&prev) = map.get(&self.id) {
                if now.0.saturating_sub(prev.0) < MOOD_CHAT_COOLDOWN_MS {
                    return None;
                }
            } else if now.0 < MOOD_CHAT_COOLDOWN_MS {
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
        let fallback = compose_offline_mood_chat(
            affect,
            mood,
            local_hour,
            &today_summary,
            top_memory.as_deref(),
        );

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
                    fallback: fallback.clone(),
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

/// 离线或未配置大模型时的优雅降级规则句：结合情绪、时段、今日专注与高权重记忆生成简短暖心话。
pub(in crate::runtime) fn compose_offline_mood_chat(
    affect: Affect,
    mood: f32,
    local_hour: u8,
    today_summary: &str,
    highlight_memory: Option<&str>,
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
    } else if affect.joy >= 0.5 || mood >= 0.72 {
        "今天心情亮晶晶的，和你窝在一起真舒服喵。"
    } else if mood <= 0.35 {
        "累了就靠着歇两分钟，我一直在旁边。"
    } else {
        "忙完这一小段记得喝口温水呀。"
    };
    if let Some(mem) = highlight_memory
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 18)
    {
        return format!("{time_lead}忽然想起「{mem}」，{mood_line}");
    }
    if today_summary.contains("工作") || today_summary.contains("专注") {
        return format!("{time_lead}今天专注得好认真，{mood_line}");
    }
    format!("{time_lead}{mood_line}")
}
