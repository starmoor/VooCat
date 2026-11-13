//! 运行时大模型回包处理、工具调用与后台工作线程轮询方法。

use super::*;

struct ToolRun {
    name: String,
    ok: bool,
    note: String,
}

fn tool_only_reply(runs: &[ToolRun]) -> String {
    if let Some(run) = runs.iter().find(|r| r.name == "set_reminder" && !r.ok) {
        return format!("喵，提醒没设上：{}", run.note);
    }
    if runs.iter().any(|r| r.name == "set_reminder" && r.ok) {
        return "好呀，记下啦，到点我叫你～".into();
    }
    if let Some(run) = runs.iter().find(|r| r.name == "remember" && !r.ok) {
        return format!("喵，这个没记上：{}", run.note);
    }
    if runs.iter().any(|r| r.name == "remember" && r.ok) {
        return "记在小本本上啦～".into();
    }
    if let Some(run) = runs.iter().find(|r| r.name == "forget") {
        return if run.ok {
            "忘掉啦～".into()
        } else {
            "喵，小本本里没找到这条呀～".into()
        };
    }
    if runs.iter().any(|r| r.ok) {
        return "好呀～".into();
    }
    match runs.first() {
        Some(run) => format!("喵，这个没做成：{}", run.note),
        None => "好呀～".into(),
    }
}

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
                Ok(result) => self.use_brain_reply(outcome.ask, result),
                Err(e) => self.handle_brain_failure(outcome.ask, &e),
            }
        }
        if !chat_done
            && let Some(text) = preview
            && !self.quick_chat_blocked()
        {
            self.world.say(text, self.clock.mono(), 6000);
        }
        if chat_done {
            let (busy, hint) = self.quick_chat_status();
            self.platform.update_chat_input(busy, &hint);
        }
        self.poll_quick_chat();
        self.flush_brain_logs();
    }

    fn flush_brain_logs(&mut self) {
        let logs = self.brain.as_mut().map_or_else(Vec::new, |b| b.take_logs());
        for e in logs {
            self.logger.log(e.level, "llm", &e.message);
            self.push_debug_log("llm", &e.message);
        }
    }

    pub(super) fn quick_chat_blocked(&self) -> bool {
        self.world.is_onboarding()
            || self.world.is_departing()
            || self.exit_code.is_some()
            || self.world.perception().password_focus
            || self.world.cover_phase() != CoverPhase::Off
    }

    fn quick_chat_status(&self) -> (bool, String) {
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
                self.world.say("…", self.clock.mono(), 15_000);
                self.platform.close_chat_input();
            } else {
                self.platform
                    .update_chat_input(true, "上一句还没想完，稍后再问");
            }
        }
    }

    /// 大模型失败时的基础回应：按与开箱第四幕共用的结果表说，反应受频率控制，聊天必答。
    fn handle_brain_failure(&mut self, ask: brain::Ask, e: &whisker_llm::client::LlmError) {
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
                let line = self.llm_fail.on_chat_failure(kind, now);
                self.world
                    .say(line, now, crate::llm_fail::FAILURE_SPEECH_MS);
            }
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
                let kind = if matches!(reason, whisker_core::mind::Reason::Reminder { .. }) {
                    whisker_core::behavior::SpeechKind::AckRequired
                } else {
                    whisker_core::behavior::SpeechKind::Passive
                };
                // 规则版的短话只有三秒，模型换的说法更长，又隔了几秒才到，至少给人五秒读完。
                self.world.say_with_kind(spoken, kind, now, ms.max(5000));
            }
            brain::Ask::Chat { text: user } => {
                // 空文本且没调任何工具时不算有效恢复，不把“接通了”与“走神了”拼在一起；
                // 仅返回工具调用（tool_only）时按执行结果给出自然猫味确认/提示语，严禁错报走神。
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

    /// 执行一个工具。返回给日志看的一句话。
    pub(in crate::runtime) fn run_tool(
        &mut self,
        name: &str,
        args: Option<serde_json::Value>,
    ) -> String {
        self.run_tool_outcome(name, args).1
    }

    fn run_tool_outcome(&mut self, name: &str, args: Option<serde_json::Value>) -> (bool, String) {
        use whisker_core::{behavior::Behavior, event::Event, stats::Action};
        let args = args.unwrap_or(serde_json::Value::Null);
        match name {
            // 名单要与 `BODY_TOOLS` 一致。
            "stretch" | "pounce" | "drink" | "eat" => {
                // 伸懒腰与规则版的久坐提醒一致：动画加数值，不只是摆个样子。
                let now = self.clock.mono();
                let (events, done): (Vec<Event>, &str) = match name {
                    "stretch" => (
                        vec![
                            Event::Action(Action::Stretch),
                            Event::Perform {
                                behavior: Behavior::Stretch,
                                now,
                            },
                        ],
                        "伸了个懒腰",
                    ),
                    "pounce" => (
                        vec![Event::Perform {
                            behavior: Behavior::Pounce,
                            now,
                        }],
                        "扑了一下",
                    ),
                    "drink" => (vec![Event::Action(Action::Drink)], "喝了口"),
                    _ => (vec![Event::Action(Action::Eat)], "吃了口"),
                };
                match self.feed(events) {
                    Ok(()) => (true, done.to_string()),
                    Err(e) => (false, format!("没做成：{e}")),
                }
            }
            "remember" => {
                let Some(note) = args.get("note").and_then(serde_json::Value::as_str) else {
                    return (false, "没给 note".into());
                };
                match self.brain.as_mut() {
                    Some(brain) => {
                        brain.memory.remember(note);
                        (
                            true,
                            format!("记下了，现在 {} 条", brain.memory.notes.len()),
                        )
                    }
                    None => (false, "没有脑子".into()),
                }
            }
            "forget" => {
                let Some(needle) = args.get("needle").and_then(serde_json::Value::as_str) else {
                    return (false, "没给 needle".into());
                };
                match self.brain.as_mut().map(|b| b.memory.forget(needle)) {
                    Some(true) => (true, "忘掉了".into()),
                    Some(false) => (false, "没有匹配的记忆".into()),
                    None => (false, "没有脑子".into()),
                }
            }
            "set_reminder" => self.tool_set_reminder_outcome(&args),
            // 带 mod 前缀的交给 mod，验参数、执行都是它的事。
            other => match self.mod_tool(other, args) {
                Some(Ok(count)) => (true, format!("{other} 交出 {count} 件事")),
                Some(Err(e)) => (false, format!("没做成：{e}")),
                None => (false, format!("不认识工具 {other}")),
            },
        }
    }

    /// 加一条定时提醒，写盘在后台线程。参数逐个验，哪个不对说哪个。
    /// mod 的 `voocat.set_reminder` 也走这里：沙箱那边验过一遍，边界上再验一遍不亏。
    pub(in crate::runtime) fn tool_set_reminder(&mut self, args: &serde_json::Value) -> String {
        self.tool_set_reminder_outcome(args).1
    }

    fn tool_set_reminder_outcome(&mut self, args: &serde_json::Value) -> (bool, String) {
        use crate::runtime::worker::{ReminderDraft, ReminderDraftSchedule};

        let Some(text) = args
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(crate::reminders::clean_text)
            .filter(|t| !t.is_empty())
        else {
            return (false, "没给 text".into());
        };
        // 写盘时超长的话会被截掉。这里先拦下，日志里才查得出这条提醒为什么短了一截。
        if text.chars().count() > crate::reminders::MAX_TEXT_CHARS {
            return (
                false,
                format!(
                    "text 太长了，最多 {} 个字",
                    crate::reminders::MAX_TEXT_CHARS
                ),
            );
        }

        let has = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
        let (has_in, has_daily, has_every) =
            (has("in_minutes"), has("daily_at"), has("every_minutes"));
        let has_window = has("from") || has("to");
        if usize::from(has_in) + usize::from(has_daily) + usize::from(has_every) > 1 {
            return (
                false,
                "in_minutes、daily_at、every_minutes 只能三选一".into(),
            );
        }

        let schedule = if has_in {
            if has_window {
                return (false, "单次提醒不能同时设 from/to 时段".into());
            }
            let Some(mins) = args
                .get("in_minutes")
                .and_then(serde_json::Value::as_u64)
                .filter(|m| (1..=60 * 24).contains(m))
            else {
                return (false, "in_minutes 要在 1 到 1440 之间".into());
            };
            let at_unix_ms = self.clock.unix().0.saturating_add(mins * 60_000);
            let target_secs = ((u64::from(self.local_now().0) + mins * 60) % 86_400) as u32;
            ReminderDraftSchedule::Once {
                label: crate::reminders::format_clock(target_secs),
                at_unix_ms,
            }
        } else if has_daily {
            if has_window {
                return (false, "每天定点提醒不能同时设 from/to 时段".into());
            }
            let Some(secs) = args
                .get("daily_at")
                .and_then(serde_json::Value::as_str)
                .and_then(crate::reminders::parse_clock)
            else {
                return (false, "daily_at 不是 09:30 这样的时间".into());
            };
            ReminderDraftSchedule::Daily {
                at_hhmm: crate::reminders::format_clock(secs),
            }
        } else {
            let Some(minutes) = args
                .get("every_minutes")
                .and_then(serde_json::Value::as_u64)
                .filter(|m| (1..=60 * 24).contains(m))
            else {
                return (false, "every_minutes 要在 1 到 1440 之间".into());
            };
            let clock = |key: &str| -> Result<Option<u32>, String> {
                match args.get(key).and_then(serde_json::Value::as_str) {
                    None => Ok(None),
                    Some(raw) => crate::reminders::parse_clock(raw)
                        .map(Some)
                        .ok_or_else(|| format!("{key} 不是 9:00 这样的时间")),
                }
            };
            let (from, to) = match (clock("from"), clock("to")) {
                (Ok(f), Ok(t)) if f.is_some() == t.is_some() => (f, t),
                (Err(m), _) | (_, Err(m)) => return (false, m),
                _ => return (false, "from 与 to 要一起给，形如 9:00".into()),
            };
            ReminderDraftSchedule::Interval {
                every_minutes: minutes,
                from,
                to,
            }
        };

        // 读、改、写都在锁里，与命令行 reminder add 排队，谁也不盖掉谁。编号由 fresh_id 在锁里
        // 看着盘上的表来定：等锁最多 3 秒，放到后台线程，写好了 `poll_worker` 收尾。
        let draft = ReminderDraft { text, schedule };
        match self.worker.as_ref() {
            Some(worker) if worker.add_reminder(self.reminders_path.clone(), draft) => {
                (true, "提醒在后台写，写好了会重读提醒表".into())
            }
            _ => (false, "后台线程不在，提醒没写".into()),
        }
    }

    /// 后台线程做完的活收尾。主循环每拍调一次。
    pub(in crate::runtime) fn poll_worker(&mut self) {
        let outcomes = match self.worker.as_mut() {
            Some(worker) => worker.poll(),
            None => return,
        };
        for done in outcomes {
            match done {
                crate::runtime::worker::SideDone::ReminderAdded(Ok(id)) => {
                    let note = match self.reload_reminders() {
                        Ok(()) => format!("加了一条提醒 {id}"),
                        Err(e) => format!("提醒 {id} 存下了但重读失败：{e}"),
                    };
                    self.logger.info("tool", &format!("set_reminder {note}"));
                }
                crate::runtime::worker::SideDone::ReminderAdded(Err(e)) => {
                    self.logger
                        .warn("tool", &format!("set_reminder 没写进去：{e}"));
                }
                crate::runtime::worker::SideDone::LlmPinged { req_id, result } => {
                    let matched = self
                        .pending_onboard_call
                        .as_ref()
                        .is_some_and(|(id, _)| *id == req_id);
                    if !matched {
                        continue;
                    }
                    let outcome = crate::onboard::evaluate_ping(
                        result.as_ref().map(|_| ()),
                        &self.persona.name,
                    );
                    let (passed, ask_keep, line) = match outcome {
                        crate::onboard::CallOutcome::Passed { line } => (true, false, line),
                        crate::onboard::CallOutcome::AskKeep { line } => {
                            (false, true, line.to_string())
                        }
                        crate::onboard::CallOutcome::Failed { line } => {
                            (false, false, line.to_string())
                        }
                    };
                    if !passed && !ask_keep {
                        self.pending_onboard_call = None;
                    }
                    if let Err(e) = self.feed(vec![Event::OnboardInput {
                        input: whisker_core::onboard::OnboardInput::CallPingResult {
                            passed,
                            ask_keep,
                            line,
                        },
                    }]) {
                        self.logger
                            .warn("onboard", &format!("处理探活结果出错：{e}"));
                    }
                }
            }
        }
    }
}

#[path = "brain_io_tests.rs"]
#[cfg(test)]
mod brain_io_tests;
