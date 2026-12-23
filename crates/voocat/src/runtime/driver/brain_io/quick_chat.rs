//! 桌面内联快捷聊天栏门控与轮询，以及大模型调用失败时的回应与控频处理。

use super::*;

impl App {
    pub(in crate::runtime::driver) fn quick_chat_blocked(&self) -> bool {
        self.world.is_onboarding()
            || self.world.is_departing()
            || self.exit_code.is_some()
            || self.world.perception().password_focus
            || self.world.cover_phase() != CoverPhase::Off
    }

    pub(super) fn quick_chat_status(&self) -> (bool, String) {
        let Some(brain) = self.brain.as_ref() else {
            return (
                false,
                "未配置大模型（可在「设置」里开启并填写 API Key）".into(),
            );
        };
        if brain.has_pending_chat() {
            (true, "正在想上一句，稍等一下…".into())
        } else {
            (
                false,
                format!("和 {} 聊一句（Enter 发送，Esc 关闭）", self.persona.name),
            )
        }
    }

    /// 在宠物附近打开桌面内联快捷聊天栏；开箱、离场或隐私捂眼期间自动拦截。
    pub(in crate::runtime) fn open_quick_chat(&mut self) {
        if self.quick_chat_blocked() {
            self.platform.close_chat_input();
            return;
        }
        let (busy, hint) = self.quick_chat_status();
        if let Err(e) = self.platform.open_chat_input(self.world.pos, &hint) {
            self.logger
                .warn("chat", &format!("打开快捷聊天栏失败：{e}"));
            return;
        }
        self.platform.update_chat_input(busy, &hint);
    }

    /// 每拍轮询桌面内联快捷聊天栏的提交内容，复用现有 `Ask::Chat` 聊天管线。
    pub(in crate::runtime) fn poll_quick_chat(&mut self) {
        if self.quick_chat_blocked() {
            self.platform.close_chat_input();
            let _ = self.platform.drain_chat_input();
            return;
        }
        let submissions = self.platform.drain_chat_input();
        for raw in submissions {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.chars().count() > crate::runtime::MAX_CHAT_CHARS {
                self.platform.update_chat_input(
                    false,
                    &format!("话太长了，最多 {} 个字", crate::runtime::MAX_CHAT_CHARS),
                );
                continue;
            }
            if crate::runtime::menu::christmas::contains_christmas_secret(trimmed) {
                self.unlock_christmas_secret(self.clock.mono());
                self.platform.close_chat_input();
                continue;
            }
            let local = self.local_now();
            let Some(brain) = self.brain.as_mut() else {
                self.platform
                    .update_chat_input(false, "没配大模型，可在「设置」里开启并填写 API Key");
                self.logger
                    .info("chat", "快捷聊天栏提交被忽略：未配置大模型");
                continue;
            };
            let queued = brain.ask(
                &self.world,
                local,
                brain::Ask::Chat {
                    text: trimmed.to_string(),
                },
            );
            if queued {
                self.logger.info("chat", "已提交桌面快捷聊天输入");
                self.park_active_reminder();
                self.world.say("…", self.clock.mono(), 15_000);
                self.platform.close_chat_input();
            } else {
                self.platform
                    .update_chat_input(true, "上一句还没想完，稍后再问");
            }
        }
    }

    /// 大模型失败时的基础回应：按与开箱第四幕共用的结果表说，反应受频率控制，聊天必答。
    pub(super) fn handle_brain_failure(
        &mut self,
        ask: brain::Ask,
        e: &whisker_llm::client::LlmError,
    ) {
        let kind = crate::llm_fail::CallFailure::from_error(e);
        let err = brain::format_err(self.brain.as_ref(), e);
        let now = self.clock.mono();
        match ask {
            brain::Ask::React { fallback, .. } => {
                self.logger
                    .warn("llm", &format!("大模型没回话，规则版的话已经说了：{err}"));
                if self.quick_chat_blocked() {
                    return;
                }
                if !self.llm_fail.should_announce_react(kind, now) {
                    return;
                }
                let rule_line = fit_speech(fallback.trim());
                if self.active_reminder.is_some() || self.has_ack_required_bubble(now) {
                    self.logger
                        .info("llm", "当前是常驻确认气泡，跳过大模型失败提示覆盖");
                    return;
                }
                if self
                    .world
                    .speech(now)
                    .is_some_and(|showing| showing != rule_line)
                {
                    self.logger
                        .info("llm", "气泡里正说着别的，这次大模型失败先不插嘴");
                    return;
                }
                self.llm_fail.mark_announced(kind, now);
                self.world
                    .say(kind.line(), now, crate::llm_fail::FAILURE_SPEECH_MS);
            }
            brain::Ask::Chat { .. } => {
                self.logger
                    .warn("llm", &format!("大模型没回话，主人这句没答上：{err}"));
                if self.quick_chat_blocked() {
                    return;
                }
                self.park_active_reminder();
                if self.has_ack_required_bubble(now) {
                    self.logger
                        .info("llm", "当前是非提醒常驻确认气泡，聊天失败不覆盖");
                    return;
                }
                let line = self.llm_fail.on_chat_failure(kind, now);
                self.world
                    .say(line, now, crate::llm_fail::FAILURE_SPEECH_MS);
            }
        }
    }
}
