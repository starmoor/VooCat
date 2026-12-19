//! 运行时大模型回包处理、快捷聊天门控、情绪感知主动闲聊与失败恢复。
//! 子模块导航：快捷聊天与失败恢复 `quick_chat`，内置工具与提醒落盘 `tools`，情绪感知主动闲聊 `mood_chat`。

use super::*;

mod mood_chat;
mod quick_chat;
mod tools;
#[cfg(test)]
pub(in crate::runtime) use mood_chat::{
    MOOD_CHAT_COOLDOWN_MS, compose_offline_mood_chat, compose_offline_mood_chat_with_personality,
    mood_chat_cooldown_ms, personality_tone_cue,
};
use tools::{ToolRun, tool_only_reply};

impl App {
    /// 大模型的结果回来了：实时显示聊天流式预览，完成时执行工具并替换最终文案；失败按结果表说并控频。
    pub(in crate::runtime) fn poll_brain(&mut self) {
        let (outcomes, preview) = match self.brain.as_mut() {
            Some(brain) => (brain.poll(), brain.take_chat_preview()),
            None => (Vec::new(), None),
        };
        self.flush_brain_logs();
        let mut chat_done = false;
        for outcome in outcomes {
            chat_done |= matches!(outcome.ask, brain::Ask::Chat { .. });
            match outcome.result {
                Ok(result) => {
                    self.record_token_usage(&result);
                    self.use_brain_reply(outcome.ask, result);
                }
                Err(e) => self.handle_brain_failure(outcome.ask, &e),
            }
        }
        if !chat_done
            && let Some(text) = preview
            && !self.quick_chat_blocked()
        {
            let now = self.clock.mono();
            self.park_active_reminder();
            if !self.has_ack_required_bubble(now) {
                self.world.say(text, now, 6000);
            }
        }
        if chat_done {
            let (busy, hint) = self.quick_chat_status();
            self.platform.update_chat_input(busy, &hint);
        }
        self.poll_quick_chat();
        self.poll_mood_chat();
        self.flush_brain_logs();
    }

    fn record_token_usage(&mut self, result: &whisker_llm::ChatOutcome) {
        let Some(usage) = result.token_usage().filter(|u| !u.is_empty()) else {
            return;
        };
        let (provider, model) = self.brain.as_ref().map_or_else(
            || ("unknown".to_string(), "unknown".to_string()),
            |b| (b.provider_name().to_string(), b.model_name().to_string()),
        );
        let day = whisker_core::time::local_parts(
            self.clock.unix(),
            self.local_offset(self.clock.mono()),
        )
        .0;
        match brain::token_usage::record(&self.dirs, day, &provider, &model, usage) {
            Ok(()) => self.logger.info(
                "llm",
                &format!(
                    "token 用量 provider={provider} model={model} in={} out={} cache_read={} cache_write={}",
                    usage.input_tokens,
                    usage.output_tokens,
                    usage.cache_read_tokens,
                    usage.cache_write_tokens,
                ),
            ),
            Err(e) => self
                .logger
                .warn("llm", &format!("记录 token 用量失败：{e}")),
        }
    }

    fn flush_brain_logs(&mut self) {
        let logs = self.brain.as_mut().map_or_else(Vec::new, |b| b.take_logs());
        for e in logs {
            self.logger.log(e.level, "llm", &e.message);
            self.push_debug_log("llm", &e.message);
        }
    }

    pub(in crate::runtime) fn use_brain_reply(
        &mut self,
        ask: brain::Ask,
        result: whisker_llm::ChatOutcome,
    ) {
        if self.quick_chat_blocked() {
            self.logger.info(
                "llm",
                "当前处于隐私、开箱或退出门控，跳过本轮大模型回复与工具调用",
            );
            return;
        }
        let mut done: Vec<&str> = Vec::new();
        let mut runs: Vec<ToolRun> = Vec::new();
        let skipped = result
            .tool_calls
            .len()
            .saturating_sub(MAX_TOOL_CALLS_PER_REPLY);
        for call in result.tool_calls.iter().take(MAX_TOOL_CALLS_PER_REPLY) {
            let name = call.function.name.as_str();
            // 同一种动作一轮只做一次：模型一轮里连叫十次 eat，数值夹住了，体重却一口涨五点。
            // 模型看不到工具的结果，拦下的只记进日志。记事与加提醒每一份参数都不一样，不受这条管，
            // 只受下面那个一轮总数的上限管。
            let body = BODY_TOOLS.contains(&name);
            let repeated = body && done.contains(&name);
            if body && !repeated {
                done.push(name);
            }
            let (ok, note) = if repeated {
                (true, "这一轮已经做过，不重复".to_string())
            } else {
                self.run_tool_outcome(name, call.arguments_json())
            };
            runs.push(ToolRun {
                name: name.to_string(),
                ok,
                note: note.clone(),
            });
            let safe_name = brain::sanitize_log(self.brain.as_ref(), name, 64);
            let safe_args = brain::sanitize_log(self.brain.as_ref(), &call.function.arguments, 200);
            let safe_note = brain::sanitize_log(self.brain.as_ref(), &note, 160);
            self.logger
                .info("tool", &format!("{safe_name} {safe_args} {safe_note}"));
        }
        if skipped > 0 {
            self.logger.warn(
                "tool",
                &format!(
                    "这一轮回了 {} 个工具调用，只做前 {MAX_TOOL_CALLS_PER_REPLY} 个，其余 {skipped} 个不做",
                    result.tool_calls.len()
                ),
            );
        }
        if self.quick_chat_blocked() {
            return;
        }
        let text = brain::clean_speech(&result.content);
        let now = self.clock.mono();
        match ask {
            brain::Ask::React {
                reason,
                fallback,
                ms,
                ..
            } => {
                // 提醒改写晚到时，若用户已经点掉确认或切到其他气泡，严禁重新挂起旧提醒。
                if let whisker_core::mind::Reason::Reminder { id } = &reason {
                    if self.active_reminder.as_ref().map(|r| r.id.as_str()) != Some(id.as_str()) {
                        self.logger
                            .info("llm", "提醒已确认或被挂起，丢弃晚到的大模型改写");
                        return;
                    }
                    if self.has_ack_required_bubble(now)
                        && self.world.bubble_reminder_id(now) != Some(id.as_str())
                    {
                        self.logger
                            .info("llm", "当前是其他常驻确认气泡，跳过提醒改写覆盖");
                        return;
                    }
                } else if self.active_reminder.is_some() || self.has_ack_required_bubble(now) {
                    self.logger
                        .info("llm", "当前存在活跃提醒或常驻确认气泡，跳过非提醒改写");
                    return;
                }
                let rule_line = fit_speech(fallback.trim());
                let same_or_empty = text.is_empty() || fit_speech(&text) == rule_line;
                if same_or_empty && !self.llm_fail.needs_recovery() {
                    return;
                }
                // 气泡里正说着别的：mod 的话、对主人的回答，或者另一次回复。这句改写晚到了，
                // 顶掉它就等于把那句吞了，宁可不说。待恢复标记此时不消费，留到下次真正开口再报。
                if self
                    .world
                    .speech(now)
                    .is_some_and(|showing| showing != rule_line)
                {
                    if !same_or_empty {
                        let safe = brain::sanitize_log(self.brain.as_ref(), &text, 200);
                        self.logger.info(
                            "llm",
                            &format!("气泡里正说着别的，这句换说法就不说了：{safe}"),
                        );
                    }
                    return;
                }
                let recovered = self.llm_fail.on_success();
                let spoken = match (recovered, same_or_empty) {
                    (Some(prefix), true) => prefix.to_string(),
                    (Some(prefix), false) => format!("{prefix}{text}"),
                    (None, false) => text,
                    (None, true) => return,
                };
                if let whisker_core::mind::Reason::Reminder { id } = reason {
                    if let Some(active) = self.active_reminder.as_mut()
                        && active.id == id
                    {
                        active.text = spoken.clone();
                    }
                    self.world.say_reminder(id, spoken, now);
                } else {
                    // 规则版的短话只有三秒，模型换的说法更长，又隔了几秒才到，至少给人五秒读完。
                    self.world.say_with_kind(
                        spoken,
                        whisker_core::behavior::SpeechKind::Passive,
                        now,
                        ms.max(5000),
                    );
                }
            }
            brain::Ask::Chat { text: user } => {
                // 空文本且没调任何工具时不算有效恢复，不把“接通了”与“走神了”拼在一起；
                // 仅返回工具调用（tool_only）时按执行结果给出自然猫味确认/提示语，严禁错报走神。
                self.park_active_reminder();
                if text.is_empty() {
                    let (spoken, remembered) = if !runs.is_empty() {
                        let reply = tool_only_reply(&runs);
                        let spoken = match self.llm_fail.on_success() {
                            Some(prefix) => format!("{prefix}{reply}"),
                            None => reply.clone(),
                        };
                        (spoken, reply)
                    } else {
                        let fallback = "喵……我刚刚走神了。".to_string();
                        (fallback.clone(), fallback)
                    };
                    self.world.say(spoken, now, 6000);
                    if let Some(brain) = self.brain.as_mut() {
                        brain.remember_turn(user, remembered);
                    }
                    return;
                }
                let spoken = match self.llm_fail.on_success() {
                    Some(prefix) => format!("{prefix}{text}"),
                    None => text.clone(),
                };
                self.world.say(spoken, now, 6000);
                if let Some(brain) = self.brain.as_mut() {
                    brain.remember_turn(user, text);
                }
            }
        }
    }
}

#[path = "brain_io_tests.rs"]
#[cfg(test)]
mod brain_io_tests;

#[cfg(test)]
mod tool_tests;
