//! 大模型与 mod 共用的内置工具分派、定时提醒落盘参数校验与后台线程收尾。

use super::*;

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
                crate::runtime::worker::SideDone::ReminderUpdated {
                    id,
                    changed,
                    result,
                } => match result {
                    Ok(()) => {
                        if changed {
                            self.broadcast_reload_reminders();
                        }
                    }
                    Err(e) => {
                        self.logger
                            .warn("reminder", &format!("提醒 {id} 状态落盘失败：{e}"));
                    }
                },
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
