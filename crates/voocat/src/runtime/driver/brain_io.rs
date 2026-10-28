//! 运行时大模型回包处理、工具调用与后台工作线程轮询方法。

use super::*;

impl App {
    /// 大模型的结果回来了：实时显示聊天流式预览，完成时执行工具并替换最终文案；失败按结果表说并控频。
    pub(in crate::runtime) fn poll_brain(&mut self) {
        let (outcomes, preview) = match self.brain.as_mut() {
            Some(brain) => (brain.poll(), brain.take_chat_preview()),
            None => (Vec::new(), None),
        };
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
        let now = self.clock.mono();
        match ask {
            brain::Ask::React { fallback, .. } => {
                self.logger
                    .warn("llm", &format!("大模型没回话，规则版的话已经说了：{e}"));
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
                    .warn("llm", &format!("大模型没回话，主人这句没答上：{e}"));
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
        let mut done: Vec<&str> = Vec::new();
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
            let note = if repeated {
                "这一轮已经做过，不重复".to_string()
            } else {
                self.run_tool(name, call.arguments_json())
            };
            self.logger.info(
                "tool",
                &format!(
                    "{} {} {}",
                    call.function.name, call.function.arguments, note
                ),
            );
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
        let text = brain::clean_speech(&result.content);
        let now = self.clock.mono();
        match ask {
            brain::Ask::React { fallback, ms, .. } => {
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
                        self.logger.info(
                            "llm",
                            &format!("气泡里正说着别的，这句换说法就不说了：{text}"),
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
                // 规则版的短话只有三秒，模型换的说法更长，又隔了几秒才到，至少给人五秒读完。
                self.world.say(spoken, now, ms.max(5000));
            }
            brain::Ask::Chat { text: user } => {
                // 空文本且没调任何工具时不算有效恢复，不把“接通了”与“走神了”拼在一起。
                if text.is_empty() {
                    let (fin, raw_c, reas_c, tools) = (
                        result.finish_reason.as_str(),
                        result.content.chars().count(),
                        result.reasoning.chars().count(),
                        result.tool_calls.len(),
                    );
                    let fin = if fin.is_empty() { "-" } else { fin };
                    self.logger.warn(
                        "llm",
                        &format!("聊天回复正文为空：finish_reason={fin} raw_content_chars={raw_c} reasoning_chars={reas_c} tool_calls={tools}"),
                    );
                    let reply = if !result.tool_calls.is_empty()
                        && let Some(recovered) = self.llm_fail.on_success()
                    {
                        recovered.to_string()
                    } else {
                        "喵……我刚刚走神了。".to_string()
                    };
                    self.world.say(reply.clone(), now, 6000);
                    if let Some(brain) = self.brain.as_mut() {
                        brain.remember_turn(user, reply);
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
                    Ok(()) => done.to_string(),
                    Err(e) => format!("没做成：{e}"),
                }
            }
            "remember" => {
                let Some(note) = args.get("note").and_then(serde_json::Value::as_str) else {
                    return "没给 note".into();
                };
                match self.brain.as_mut() {
                    Some(brain) => {
                        brain.memory.remember(note);
                        format!("记下了，现在 {} 条", brain.memory.notes.len())
                    }
                    None => "没有脑子".into(),
                }
            }
            "forget" => {
                let Some(needle) = args.get("needle").and_then(serde_json::Value::as_str) else {
                    return "没给 needle".into();
                };
                match self.brain.as_mut().map(|b| b.memory.forget(needle)) {
                    Some(true) => "忘掉了".into(),
                    Some(false) => "没有匹配的记忆".into(),
                    None => "没有脑子".into(),
                }
            }
            "set_reminder" => self.tool_set_reminder(&args),
            // 带 mod 前缀的交给 mod，验参数、执行都是它的事。
            other => match self.mod_tool(other, args) {
                Some(Ok(count)) => format!("{other} 交出 {count} 件事"),
                Some(Err(e)) => format!("没做成：{e}"),
                None => format!("不认识工具 {other}"),
            },
        }
    }

    /// 加一条定时提醒，写字盘在后台线程。参数逐个验，哪个不对说哪个。
    /// mod 的 `voocat.set_reminder` 也走这里：沙箱那边验过一遍，边界上再验一遍不亏。
    pub(in crate::runtime) fn tool_set_reminder(&mut self, args: &serde_json::Value) -> String {
        let Some(text) = args
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(crate::reminders::clean_text)
            .filter(|t| !t.is_empty())
        else {
            return "没给 text".into();
        };
        // 写盘时超长的话会被截掉。这里先拦下，日志里才查得出这条提醒为什么短了一截。
        if text.chars().count() > crate::reminders::MAX_TEXT_CHARS {
            return format!(
                "text 太长了，最多 {} 个字",
                crate::reminders::MAX_TEXT_CHARS
            );
        }
        let Some(minutes) = args
            .get("every_minutes")
            .and_then(serde_json::Value::as_u64)
            .filter(|m| (5..=60 * 24).contains(m))
        else {
            return "every_minutes 要在 5 到 1440 之间".into();
        };
        let clock = |key: &str| -> Result<Option<u32>, String> {
            match args.get(key).and_then(serde_json::Value::as_str) {
                None => Ok(None),
                Some(text) => crate::reminders::parse_clock(text)
                    .map(Some)
                    .ok_or_else(|| format!("{key} 不是 9:00 这样的时间")),
            }
        };
        let (from, to) = match (clock("from"), clock("to")) {
            (Ok(f), Ok(t)) if f.is_some() == t.is_some() => (f, t),
            (Err(m), _) | (_, Err(m)) => return m,
            _ => return "from 与 to 要一起给，形如 9:00".into(),
        };
        // 读、改、写都在锁里，与命令行 reminder add 排队，谁也不盖掉谁。编号由 fresh_id 在锁里
        // 看着盘上的表来定：等锁最多 3 秒，放到后台线程，写好了 `poll_worker` 收尾。
        let draft = crate::runtime::worker::ReminderDraft {
            text,
            every_minutes: minutes,
            from,
            to,
        };
        match self.worker.as_ref() {
            Some(worker) if worker.add_reminder(self.reminders_path.clone(), draft) => {
                "提醒在后台写，写好了会重读提醒表".into()
            }
            _ => "后台线程不在，提醒没写".into(),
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use whisker_core::{event::Event, geom::Point, time::MonoMs};
    use whisker_platform::{
        headless::HeadlessPlatform,
        info::{ForegroundInfo, MemoryInfo, Monitor, RawWindow, SensorReport, SessionInfo},
        platform::{ControlListener, NamedLock, Platform},
        surface::{Surface, UiEvent},
    };
    use whisker_render::frame::Frame;

    use crate::runtime::{MAX_CHAT_CHARS, tests as rt_tests};

    #[derive(Default)]
    struct ChatLog {
        opens: Vec<(Point, String)>,
        closes: usize,
        updates: Vec<(bool, String)>,
        queued: Vec<String>,
    }
    struct MockChat(Mutex<ChatLog>);

    macro_rules! fwd_plat {
        ($(fn $n:ident(&self $(, $a:ident: $t:ty)*) -> $r:ty;)*) => {
            $(fn $n(&self $(, $a: $t)*) -> $r { HeadlessPlatform.$n($($a),*) })*
        };
    }

    impl Platform for MockChat {
        fn name(&self) -> &'static str {
            "mock-chat"
        }
        fwd_plat! {
            fn monitors(&self) -> std::io::Result<Vec<Monitor>>;
            fn cursor_pos(&self) -> std::io::Result<Point>;
            fn session(&self) -> std::io::Result<SessionInfo>;
            fn memory(&self) -> std::io::Result<MemoryInfo>;
            fn open_surface(&self, p: Point, s: Point) -> std::io::Result<Box<dyn Surface>>;
            fn open_control(&self, id: &str) -> std::io::Result<Box<dyn ControlListener>>;
            fn control_request(&self, id: &str, l: &str) -> std::io::Result<String>;
            fn local_offset_secs(&self, u: whisker_core::time::UnixMs) -> i32;
            fn capture_region(&self, r: whisker_core::geom::Rect) -> std::io::Result<Frame>;
            fn left_button_down(&self) -> std::io::Result<bool>;
            fn foreground(&self) -> std::io::Result<Option<ForegroundInfo>>;
            fn focused_is_password(&self) -> std::io::Result<bool>;
            fn visible_windows(&self) -> std::io::Result<Vec<RawWindow>>;
            fn last_input_ms(&self) -> std::io::Result<u64>;
            fn boot_time(&self) -> std::io::Result<whisker_core::time::UnixMs>;
            fn try_lock(&self, name: &str) -> std::io::Result<Option<Box<dyn NamedLock>>>;
        }
        fn open_chat_input(&self, a: Point, h: &str) -> std::io::Result<()> {
            self.0.lock().unwrap().opens.push((a, h.into()));
            Ok(())
        }
        fn close_chat_input(&self) {
            self.0.lock().unwrap().closes += 1;
        }
        fn update_chat_input(&self, b: bool, h: &str) {
            self.0.lock().unwrap().updates.push((b, h.into()));
        }
        fn drain_chat_input(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap().queued)
        }
    }

    #[test]
    fn quick_chat_gates_and_filters_submissions() {
        let plat = Arc::new(MockChat(Mutex::new(ChatLog::default())));
        let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(120, 240), None);
        app.platform = plat.clone();
        app.open_quick_chat();
        plat.0.lock().unwrap().queued =
            vec!["   ".into(), "喵".repeat(MAX_CHAT_CHARS + 1), "早安".into()];
        app.poll_quick_chat();
        let log = plat.0.lock().unwrap();
        assert_eq!((log.opens.len(), log.opens[0].0), (1, app.world.pos));
        assert!(log.updates.len() == 3 && log.updates[1].1.contains("最多"));
        assert!(log.updates[2].1.contains("没配大模型"));
        drop(log);
        app.exit_code = Some(0);
        app.open_quick_chat();
        assert!(plat.0.lock().unwrap().opens.len() == 1 && plat.0.lock().unwrap().closes >= 1);
        app.exit_code = None;
        app.feed(vec![Event::OnboardStart {
            act: whisker_core::onboard::OnboardAct::Package,
            replay: true,
            name: "小橘".into(),
            now: MonoMs(10),
        }])
        .unwrap();
        plat.0.lock().unwrap().queued.push("你好".into());
        app.poll_quick_chat();
        assert!(plat.0.lock().unwrap().queued.is_empty() && plat.0.lock().unwrap().closes >= 2);
    }

    #[test]
    fn double_click_opens_quick_chat_on_body_and_falls_back_when_blocked() {
        struct OneShot(Vec<UiEvent>);
        macro_rules! ok_fn {
            (ref $(fn $n:ident(&self) -> $r:ty = $v:expr;)*) => { $(fn $n(&self) -> $r { $v })* };
            ($(fn $n:ident(&mut self $(, $a:ident: $t:ty)*) -> $r:ty = $v:expr;)*) => {
                $(fn $n(&mut self $(, $a: $t)*) -> $r { $v })*
            };
        }
        impl Surface for OneShot {
            fn drain(&mut self) -> Vec<UiEvent> {
                std::mem::take(&mut self.0)
            }
            ok_fn! { ref
                fn rect(&self) -> std::io::Result<whisker_core::geom::Rect> = Ok(whisker_core::geom::Rect::new(0, 0, 192, 288));
                fn dpi_scale(&self) -> f32 = 1.0;
                fn snapshot(&self) -> std::io::Result<Frame> = Err(std::io::Error::other("mock"));
            }
            ok_fn! {
                fn pump(&mut self, _t: u32) -> bool = true;
                fn start_sensors(&mut self) -> std::io::Result<SensorReport> = Err(std::io::Error::other("mock"));
                fn present(&mut self, _f: &Frame) -> std::io::Result<()> = Ok(());
                fn move_to(&mut self, _p: Point) -> std::io::Result<()> = Ok(());
                fn set_click_through(&mut self, _o: bool) -> std::io::Result<()> = Ok(());
                fn capture_mouse(&mut self, _o: bool) -> () = ();
                fn popup_menu(&mut self, _i: &[&str]) -> std::io::Result<Option<usize>> = Ok(None);
                fn rearm_sensors(&mut self) -> std::io::Result<()> = Ok(());
            }
        }
        let plat = Arc::new(MockChat(Mutex::new(ChatLog::default())));
        let (mut app, _) = rt_tests::app(rt_tests::monitors(), Point::new(10, 20), None);
        app.platform = plat.clone();
        let (bx, by) = (0..app.frame.height as i32)
            .flat_map(|y| (0..app.frame.width as i32).map(move |x| (x, y)))
            .find(|&(x, y)| app.on_body(Point::new(10 + x, 20 + y)))
            .expect("首帧应包含宠物不透明像素");
        let dbl = UiEvent::LeftDoubleClick { x: bx, y: by };
        app.surface = Some(Box::new(OneShot(vec![dbl])));
        assert!(app.collect_ui().is_empty() && plat.0.lock().unwrap().opens.len() == 1);
        app.exit_code = Some(0);
        app.surface = Some(Box::new(OneShot(vec![dbl])));
        assert!(matches!(
            app.collect_ui().as_slice(),
            [Event::DragStart { .. }]
        ));
        assert_eq!(plat.0.lock().unwrap().opens.len(), 1);
    }
}
