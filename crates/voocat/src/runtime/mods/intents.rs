//! mod 钩子派发、工具路由、意图落地与气泡排队刷新。

use serde_json::{Value as Json, json};
use whisker_core::{
    behavior::{Behavior, MicroId, SpeechKind},
    event::Event,
    mind::{Reason, SpeakTier},
    perceive::Signal,
    stats::Action,
    time::MonoMs,
};
use whisker_mod::{Intent, ModError, NAME_SEPARATOR};

use super::{
    App, SPEECH_QUEUE_CAP, TIMER_POLL_MS,
    mapping::{
        map_speech_kind, pomodoro_phase_key, signal_detail, speech_duration_ms, surface_key,
    },
    reason_detail,
};

impl App {
    /// 猫要说话之前问一圈 mod。有 mod 交回一句新话就交出去，由调用方换掉屏幕上那句；
    /// 钩子里顺手交出的事在这里就做了。清洗完只剩空白的当作没改。
    pub(in crate::runtime) fn mod_speech(&mut self, reason: &Reason, text: &str) -> Option<String> {
        if !self.mods.has_active() {
            return None;
        }
        self.refresh_mod_state();
        let detail = self.speech_detail(reason);
        let outcome = self.mods.host.on_speech(reason.key(), text, detail);
        self.note_mod_failures();
        self.sync_mods_if_disabled_changed();
        let mut intents = outcome.intents;
        if reason.speak_tier() == SpeakTier::Flavor && !intents.is_empty() {
            self.logger.info(
                "mod",
                &format!(
                    "插曲台词 {} 丢弃了 {} 条副作用意图",
                    reason.key(),
                    intents.len()
                ),
            );
            intents.clear();
        }
        self.apply_mod_intents("钩子 speech", intents);
        outcome
            .text
            .map(|text| crate::runtime::brain::clean_speech(&text))
            .filter(|text| !text.is_empty())
    }

    /// 构造传给 `on_speech` 的只读脱敏 `detail`；`Flavor` 额外补充脱敏微上下文（零标题/路径）。
    pub(super) fn speech_detail(&self, reason: &Reason) -> Json {
        let mut detail = reason_detail(reason);
        if let Some(map) = detail.as_object_mut() {
            map.insert("day_phase".into(), json!(self.world.day_phase().as_str()));
            if matches!(reason, Reason::Flavor(_)) {
                let focus_category = self
                    .world
                    .perception()
                    .focus
                    .as_ref()
                    .map(|f| f.category.label());
                let pomo = self.world.pomodoro_status(self.clock.mono());
                map.insert("focus_category".into(), json!(focus_category));
                map.insert("work_minutes".into(), json!(self.world.work_ms() / 60_000));
                map.insert("surface".into(), json!(surface_key(self.world.support())));
                map.insert(
                    "pomodoro_phase".into(),
                    json!(pomodoro_phase_key(pomo.phase)),
                );
            }
        }
        detail
    }

    /// 内核交出一条信号，转给订阅了 signal 的 mod。
    pub(in crate::runtime) fn mod_signal(&mut self, signal: &Signal) {
        if !self.mods.has_active()
            || self.is_mod_lifecycle_blocked()
            || self.is_mod_privacy_masked()
        {
            return;
        }
        self.refresh_mod_state();
        let (name, detail) = signal_detail(signal);
        let intents = self.mods.host.on_signal(name, detail);
        self.note_mod_failures();
        self.sync_mods_if_disabled_changed();
        self.apply_mod_intents("钩子 signal", intents);
    }

    /// 到点的定时器。隔一秒看一次。
    pub(in crate::runtime) fn mod_timers(&mut self, now: MonoMs) {
        if !self.mods.has_active()
            || self.is_mod_lifecycle_blocked()
            || self.is_mod_privacy_masked()
        {
            return;
        }
        if now.0.saturating_sub(self.mods.last_timer_poll.0) < TIMER_POLL_MS {
            return;
        }
        self.mods.last_timer_poll = now;
        self.refresh_mod_state();
        let due = self.mods.host.timers_due(now.0);
        self.note_mod_failures();
        self.sync_mods_if_disabled_changed();
        for (mod_id, intents) in due {
            self.apply_mod_intents(&format!("mod {mod_id} 的定时器"), intents);
        }
    }

    /// 工具名带 mod 前缀就交给 mod。None 表示不是哪个装着的 mod 的工具。
    pub(in crate::runtime) fn mod_tool(
        &mut self,
        name: &str,
        args: Json,
    ) -> Option<Result<usize, ModError>> {
        let mod_id = name.split_once(NAME_SEPARATOR)?.0;
        if !self.mods.host.owns(mod_id) {
            return None;
        }
        self.refresh_mod_state();
        let called = self.mods.host.call_tool(name, args);
        self.sync_mods_if_disabled_changed();
        match called {
            Ok(intents) => {
                let count = intents.len();
                self.apply_mod_intents(&format!("工具 {name}"), intents);
                Some(Ok(count))
            }
            Err(e) => Some(Err(e)),
        }
    }

    /// 把 mod 交出的意图翻成内核事件或受控动作。一条失败只记日志，后面的照做。
    pub(in crate::runtime) fn apply_mod_intents(&mut self, source: &str, intents: Vec<Intent>) {
        for intent in intents {
            match intent {
                Intent::Say { text } => {
                    self.say_from_mod_with_kind(text, SpeechKind::Passive, source);
                }
                Intent::SayWithKind { text, kind } => {
                    self.say_from_mod_with_kind(text, map_speech_kind(kind), source);
                }
                Intent::Act { action } => {
                    let now = self.clock.mono();
                    let events = match action {
                        whisker_mod::Action::Stretch => vec![
                            Event::Action(Action::Stretch),
                            Event::Perform {
                                behavior: Behavior::Stretch,
                                now,
                            },
                        ],
                        whisker_mod::Action::Pounce => vec![Event::Perform {
                            behavior: Behavior::Pounce,
                            now,
                        }],
                        whisker_mod::Action::Drink => vec![Event::Action(Action::Drink)],
                        whisker_mod::Action::Eat => vec![Event::Action(Action::Eat)],
                    };
                    if let Err(e) = self.feed(events) {
                        self.logger
                            .warn("mod", &format!("{source} 的动作没做成：{e}"));
                    }
                }
                Intent::Micro { id } => {
                    if self.is_mod_lifecycle_blocked() || self.is_mod_privacy_masked() {
                        continue;
                    }
                    match MicroId::parse(&id) {
                        Some(micro_id) => {
                            if let Err(reason) = self.world.force_micro(micro_id, None) {
                                self.logger.info(
                                    "mod",
                                    &format!("{source} 的微动作 {id} 未触发：{reason}"),
                                );
                            }
                        }
                        None => {
                            self.logger
                                .warn("mod", &format!("{source} 的微动作 {id} 不在白名单中"));
                        }
                    }
                }
                Intent::SetReminder {
                    text,
                    every_minutes,
                    from,
                    to,
                } => {
                    let args = json!({
                        "text": text,
                        "every_minutes": every_minutes,
                        "from": from.map(crate::reminders::format_clock),
                        "to": to.map(crate::reminders::format_clock),
                    });
                    let note = self.tool_set_reminder(&args);
                    self.logger.info("mod", &format!("{source} 加提醒：{note}"));
                }
                Intent::Remember { note } => {
                    match self.brain.as_mut() {
                        Some(brain) => brain.memory.remember(&note),
                        None => self.memory_without_brain.remember(&note),
                    }
                    self.logger.info("mod", &format!("{source} 记下：{note}"));
                }
            }
        }
    }

    /// mod 让猫说一句话（默认普通档位，测试辅助）。
    #[cfg(test)]
    pub(in crate::runtime) fn say_from_mod(&mut self, text: String, source: &str) {
        self.say_from_mod_with_kind(text, SpeechKind::Passive, source);
    }

    /// mod 让猫以指定交互档位说一句话；受生命周期/隐私捂眼门控与排队上限保护，不顶掉正在说的气泡。
    pub(in crate::runtime) fn say_from_mod_with_kind(
        &mut self,
        text: String,
        kind: SpeechKind,
        source: &str,
    ) {
        if self.is_mod_lifecycle_blocked() {
            return;
        }
        let text = crate::runtime::brain::clean_speech(&text);
        if text.is_empty() {
            return;
        }
        let now = self.clock.mono();
        if !self.is_mod_privacy_masked() && self.world.speech(now).is_none() {
            self.world
                .say_with_kind(text, kind, now, speech_duration_ms(kind));
            return;
        }
        if self.mods.queued_speech.len() >= SPEECH_QUEUE_CAP {
            self.logger
                .warn("mod", &format!("{source}：猫的话排满了，丢掉一句 {text}"));
            return;
        }
        self.mods
            .queued_speech
            .push_back((text, kind, source.to_string()));
    }

    /// 气泡空出来就把排队的 mod 的话按先后说出去。每拍调一次。
    pub(in crate::runtime) fn flush_mod_speech(&mut self) {
        if self.is_mod_lifecycle_blocked() || self.is_mod_privacy_masked() {
            return;
        }
        let now = self.clock.mono();
        if self.world.speech(now).is_none()
            && let Some((text, kind, _)) = self.mods.queued_speech.pop_front()
        {
            self.world
                .say_with_kind(text, kind, now, speech_duration_ms(kind));
        }
    }
}
