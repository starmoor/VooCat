//! 大模型与 mod 共用的内置工具分派、工具兜底话术与后台线程收尾（提醒类工具见 `reminders` 子模块）。

use super::*;

mod reminders;
#[cfg(test)]
pub(super) use reminders::parse_at_spec;

pub(super) struct ToolRun {
    pub(super) name: String,
    pub(super) ok: bool,
    pub(super) note: String,
}

pub(super) fn tool_only_reply(runs: &[ToolRun]) -> String {
    if let Some(run) = runs.iter().find(|r| r.name == "set_reminder" && !r.ok) {
        return format!("喵，提醒没设上：{}", run.note);
    }
    if runs.iter().any(|r| r.name == "set_reminder" && r.ok) {
        return "好呀，记下啦，到点我叫你～".into();
    }
    if let Some(run) = runs.iter().find(|r| r.name == "cancel_reminder" && !r.ok) {
        return format!("喵，提醒没取消掉：{}", run.note);
    }
    if runs.iter().any(|r| r.name == "cancel_reminder" && r.ok) {
        return "好呀，帮主人取消掉啦～".into();
    }
    if let Some(run) = runs.iter().find(|r| r.name == "list_reminders" && !r.ok) {
        return format!("喵，提醒清单没查到：{}", run.note);
    }
    if let Some(run) = runs.iter().find(|r| r.name == "list_reminders" && r.ok) {
        return format!("喵，{}", run.note);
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
    /// 执行一个工具。返回给日志看的一句话。
    pub(in crate::runtime) fn run_tool(
        &mut self,
        name: &str,
        args: Option<serde_json::Value>,
    ) -> String {
        self.run_tool_outcome(name, args).1
    }

    pub(super) fn run_tool_outcome(
        &mut self,
        name: &str,
        args: Option<serde_json::Value>,
    ) -> (bool, String) {
        use whisker_core::{
            affect::AffectChannel, behavior::Behavior, event::Event, stats::Action,
        };
        let args = args.unwrap_or(serde_json::Value::Null);
        match name {
            // 名单要与 `BODY_TOOLS` 一致。
            "stretch" | "pounce" | "drink" | "eat" | "knead" | "groom" | "yawn" | "nap" => {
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
                    "eat" => (vec![Event::Action(Action::Eat)], "吃了口"),
                    "knead" => (
                        vec![Event::Perform {
                            behavior: Behavior::Knead,
                            now,
                        }],
                        "踩了会儿奶",
                    ),
                    "groom" => (
                        vec![Event::Perform {
                            behavior: Behavior::Groom,
                            now,
                        }],
                        "理了理毛",
                    ),
                    "yawn" => (
                        vec![Event::Perform {
                            behavior: Behavior::Yawn,
                            now,
                        }],
                        "打了个哈欠",
                    ),
                    _ => {
                        if self.world.nest_status().placed {
                            (vec![Event::NapInNest], "回猫窝打个盹")
                        } else {
                            (
                                vec![Event::Perform {
                                    behavior: Behavior::Yawn,
                                    now,
                                }],
                                "犯困打了个哈欠",
                            )
                        }
                    }
                };
                match self.feed(events) {
                    Ok(()) => (true, done.to_string()),
                    Err(e) => (false, format!("没做成：{e}")),
                }
            }
            "react_mood" => {
                let raw_mood = args
                    .get("mood")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase());
                let (channel, mood_name) = match raw_mood.as_deref() {
                    Some("joy") => (AffectChannel::Joy, "joy"),
                    Some("fear") => (AffectChannel::Fear, "fear"),
                    Some("anger") => (AffectChannel::Anger, "anger"),
                    _ => return (false, "mood 须为 joy / fear / anger".into()),
                };
                let intensity = match args.get("intensity") {
                    None | Some(serde_json::Value::Null) => 0.35_f32,
                    Some(v) => match v.as_f64() {
                        Some(n) if n.is_finite() => (n as f32).clamp(0.10, 0.60),
                        _ => return (false, "intensity 须为有限数字".into()),
                    },
                };
                self.world.apply_affect_impulse(channel, intensity);
                self.world.nudge_personality_from_chat(channel, intensity);
                if intensity >= crate::usage_summary::chat_affect::SIGNIFICANT_INTENSITY {
                    let offset = self.local_offset(self.clock.mono());
                    let (today, _) = whisker_core::time::local_parts(self.clock.unix(), offset);
                    if let Err(e) =
                        crate::usage_summary::chat_affect::record(&self.dirs, today, channel)
                    {
                        self.logger
                            .warn("affect", &format!("保存对话情绪波动记录失败：{e}"));
                    }
                }
                (
                    true,
                    format!(
                        "心情波动 {mood_name} +{intensity:.2}，当前{}",
                        self.world.affect().label()
                    ),
                )
            }
            "remember" => {
                let Some(note) = args.get("note").and_then(serde_json::Value::as_str) else {
                    return (false, "没给 note".into());
                };
                let is_core = args
                    .get("core")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                match self.brain.as_mut() {
                    Some(brain) => {
                        if is_core {
                            brain.memory.remember_core(note);
                        } else {
                            brain.memory.remember(note);
                        }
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
            "list_reminders" => self.tool_list_reminders_outcome(&args),
            "cancel_reminder" => self.tool_cancel_reminder_outcome(&args),
            // 带 mod 前缀的交给 mod，验参数、执行都是它的事。
            other => match self.mod_tool(other, args) {
                Some(Ok(count)) => (true, format!("{other} 交出 {count} 件事")),
                Some(Err(e)) => (false, format!("没做成：{e}")),
                None => (false, format!("不认识工具 {other}")),
            },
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
                        Ok(()) => {
                            self.broadcast_reload_reminders();
                            format!("加了一条提醒 {id}")
                        }
                        Err(e) => format!("提醒 {id} 存下了但重读失败：{e}"),
                    };
                    self.logger.info("tool", &format!("set_reminder {note}"));
                }
                crate::runtime::worker::SideDone::ReminderAdded(Err(e)) => {
                    self.logger
                        .warn("tool", &format!("set_reminder 没写进去：{e}"));
                }
                crate::runtime::worker::SideDone::ReminderRemoved {
                    id,
                    removed,
                    result,
                } => match result {
                    Ok(()) if removed => {
                        let note = match self.reload_reminders() {
                            Ok(()) => {
                                self.broadcast_reload_reminders();
                                format!("已取消提醒 {id}")
                            }
                            Err(e) => format!("提醒 {id} 已删但重读失败：{e}"),
                        };
                        self.logger.info("tool", &format!("cancel_reminder {note}"));
                    }
                    Ok(()) => {
                        self.logger
                            .info("tool", &format!("cancel_reminder 未找到编号为 {id} 的提醒"));
                    }
                    Err(e) => {
                        self.logger
                            .warn("tool", &format!("cancel_reminder 删除 {id} 失败：{e}"));
                    }
                },
                crate::runtime::worker::SideDone::ReminderUpdated {
                    id,
                    changed,
                    result,
                } => match result {
                    Ok(()) => {
                        if changed {
                            self.refresh_reminders_summary();
                            self.broadcast_reload_reminders();
                        }
                    }
                    Err(e) => {
                        self.logger
                            .warn("reminder", &format!("提醒 {id} 状态落盘失败：{e}"));
                    }
                },
                crate::runtime::worker::SideDone::ReminderSnoozed {
                    id,
                    changed,
                    result,
                } => self.on_reminder_snoozed(id, changed, result),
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
                crate::runtime::worker::SideDone::ModelsListed { req_id, result } => {
                    self.finish_onboard_models(req_id, result);
                }
            }
        }
    }
}
