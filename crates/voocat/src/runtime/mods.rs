//! mod 接线：把猫的现状递给 mod，把 mod 交出的意图翻成内核的 Event。
//! 子模块导航：键值映射 `mapping`、声明式序列帧形象包桥接 `sprites`。mod 自己碰不到内核，这条路是它影响猫的唯一通道。

use std::{cell::RefCell, collections::VecDeque, path::PathBuf, rc::Rc};

use serde_json::{Value as Json, json};
use whisker_core::{
    behavior::{Behavior, MicroId, SpeechKind},
    event::Event,
    gaze::CoverPhase,
    mind::{Reason, SpeakTier},
    perceive::Signal,
    stats::Action,
    time::{Clock, MonoMs},
};
use whisker_llm::ToolDef;
use whisker_mod::{HostFns, Intent, ModError, ModHost, ModReport, NAME_SEPARATOR, PersonaExtra};
use whisker_render::{cat::Look, sprite_pack::SpritePack};

mod mapping;
mod sprites;
use mapping::{
    map_speech_kind, pomodoro_phase_key, presence_key, reason_detail, signal_detail,
    speech_duration_ms, surface_key,
};

pub(super) fn behavior_key(behavior: Behavior) -> &'static str {
    mapping::behavior_key(behavior)
}

use super::App;

/// 定时器隔这么久看一次。
const TIMER_POLL_MS: u64 = 1000;
/// mod 让猫说的一句话挂多久。
const MOD_SPEECH_MS: u64 = 6000;
/// 猫正在说话时，mod 的话最多排这么多句，再来的丢掉并记日志。
const SPEECH_QUEUE_CAP: usize = 4;

/// 一只猫装着的 mod，以及它们共用的现状快照。
pub(super) struct Mods {
    host: ModHost,
    /// 进 mod 之前刷一遍。沙箱里读现状的函数只能读到它：那个函数在 mod 的回调里被调，
    /// 那时整个 App 正被借走，没法再去问内核。
    state: Rc<RefCell<Json>>,
    last_timer_poll: MonoMs,
    /// 最近一次装载里没装上的。装载报告只在那一下有，`mod list` 要一直看得到。
    failed: Vec<ModReport>,
    /// 猫正在说话时排队的 mod 的话，连带气泡档位与来源。
    pub(super) queued_speech: VecDeque<(String, SpeechKind, String)>,
    /// 上次同步给大模型时还在干活的 mod 数。变了说明有 mod 中途被停用，工具表要重同步。
    synced_active: usize,
    /// 缓存的声明式 PNG 序列帧形象包（来源 mod id + 已解码 `SpritePack`）。
    sprite_pack: Option<(String, SpritePack)>,
    /// 最近一次加载/重载序列帧形象包产生的非致命告警，供日志输出。
    sprite_warnings: Vec<String>,
}

impl Mods {
    /// 从 `root` 下的子目录装 mod，再装上编进程序的内置 mod。装不上的只在报告里，不拦实例。
    pub(super) fn load(root: PathBuf, clock: &Clock) -> (Mods, Vec<ModReport>) {
        Mods::load_from(root, clock, crate::builtin::all())
    }

    /// 只装盘上的，不带内置的。测盘上 mod 自己的行为时用，省得默认台词的钩子抢着接话。
    #[cfg(test)]
    pub(super) fn load_disk(root: PathBuf, clock: &Clock) -> (Mods, Vec<ModReport>) {
        Mods::load_from(root, clock, &[])
    }

    /// 一个盘上目录都没有、只装着内置 mod 的实例。测试用。
    #[cfg(test)]
    pub(super) fn bundled_only(clock: &Clock) -> Mods {
        let (mods, reports) = Mods::load_from(PathBuf::new(), clock, crate::builtin::all());
        assert!(reports.iter().all(|report| report.ok), "{reports:?}");
        mods
    }

    fn load_from(
        root: PathBuf,
        clock: &Clock,
        bundled: &[whisker_mod::BundledMod],
    ) -> (Mods, Vec<ModReport>) {
        let state = Rc::new(RefCell::new(Json::Null));
        let reader = Rc::clone(&state);
        let clock = clock.clone();
        let (host, reports) = ModHost::load_with(
            root,
            Rc::new(HostFns {
                state: Rc::new(move || reader.borrow().clone()),
                now_ms: Rc::new(move || clock.mono().0),
            }),
            bundled,
        );
        let failed = failures(&reports);
        let (sprite_pack, sprite_warnings) = sprites::load_sprite_pack(&host);
        (
            Mods {
                host,
                state,
                last_timer_poll: MonoMs(0),
                failed,
                queued_speech: VecDeque::new(),
                synced_active: 0,
                sprite_pack,
                sprite_warnings,
            },
            reports,
        )
    }

    /// 排着队的 mod 的话，先排的在前，测试用。
    #[cfg(test)]
    pub(super) fn queued(&self) -> Vec<String> {
        self.queued_speech
            .iter()
            .map(|(text, _, _)| text.clone())
            .collect()
    }

    /// 测试用：把上次看定时器的时刻钉在 `now`。
    #[cfg(test)]
    pub(super) fn set_last_timer_poll(&mut self, now: MonoMs) {
        self.last_timer_poll = now;
    }

    /// 一个 mod 都没有的空宿主。测试用。
    #[cfg(test)]
    pub(super) fn empty() -> Mods {
        Mods {
            host: ModHost::empty(),
            state: Rc::new(RefCell::new(Json::Null)),
            last_timer_poll: MonoMs(0),
            failed: Vec::new(),
            queued_speech: VecDeque::new(),
            synced_active: 0,
            sprite_pack: None,
            sprite_warnings: Vec::new(),
        }
    }

    pub(super) fn reload(&mut self) -> Vec<ModReport> {
        let reports = self.host.reload();
        self.failed = failures(&reports);
        self.queued_speech.clear();
        let (sprite_pack, sprite_warnings) = sprites::load_sprite_pack(&self.host);
        self.sprite_pack = sprite_pack;
        self.sprite_warnings = sprite_warnings;
        reports
    }

    /// 当前启用的声明式 PNG 序列帧形象包（未启用或全部解码失败时为 `None`，回落矢量骨架）。
    pub(super) fn sprite_pack(&self) -> Option<&SpritePack> {
        self.sprite_pack.as_ref().map(|(_, pack)| pack)
    }

    /// 当前序列帧形象包的来源 mod id。
    pub(super) fn sprite_pack_mod_id(&self) -> Option<&str> {
        self.sprite_pack.as_ref().map(|(id, _)| id.as_str())
    }

    /// 取走最近一次加载/重载序列帧形象包产生的非致命告警。
    pub(super) fn take_sprite_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.sprite_warnings)
    }

    /// 第一个交了配色且用得上的 mod 说了算。用不上的记一句，mod 照常用。
    pub(super) fn look(&self) -> Result<Option<(String, Look)>, String> {
        let Some((mod_id, table)) = self.host.look_overrides().into_iter().next() else {
            return Ok(None);
        };
        match Look::orange().with_overrides(&table) {
            Ok(look) => Ok(Some((mod_id, look))),
            Err(error) => Err(format!("mod {mod_id} 的配色没用上：{error}")),
        }
    }

    /// mod 的工具翻成大模型的工具表。
    pub(super) fn tool_defs(&self) -> Vec<ToolDef> {
        self.host
            .tools()
            .into_iter()
            .map(|tool| {
                ToolDef::function(
                    tool.full_name(),
                    tool.spec.description,
                    tool.spec.parameters,
                )
            })
            .collect()
    }

    pub(super) fn persona_extras(&self) -> Vec<PersonaExtra> {
        self.host.persona_extras()
    }

    /// 给 `voocat mod list` 看的清单，直接当控制通道的回复：装上的、各自登记了多少，
    /// 加没装上的与原因，加被停用的。
    pub(super) fn summary(&self) -> Json {
        let summary = self.host.summary();
        json!({
            "ok": true,
            "root": summary["root"],
            "mods": summary["mods"],
            "failed": self.failed.iter().map(|r| json!({"id": r.id, "message": r.message})).collect::<Vec<_>>(),
            "paused": summary["paused"],
            "bundled": summary["bundled"],
        })
    }

    fn has_active(&self) -> bool {
        self.active_count() > 0
    }

    /// 还在干活的 mod 有几个，停用的不算。
    pub(super) fn active_count(&self) -> usize {
        self.host.active_count()
    }
}

fn failures(reports: &[ModReport]) -> Vec<ModReport> {
    reports
        .iter()
        .filter(|report| !report.ok)
        .cloned()
        .collect()
}

impl App {
    /// mod 装完、重载后，或者有 mod 中途被停用后，把工具与人设同步给大模型。没配大模型就只记下活跃数。
    pub(super) fn sync_mod_context(&mut self) {
        self.mods.synced_active = self.mods.host.active_count();
        let Some(brain) = self.brain.as_mut() else {
            return;
        };
        brain.set_mod_context(self.mods.tool_defs(), self.mods.persona_extras());
    }

    fn sync_mods_if_disabled_changed(&mut self) {
        if self.mods.host.active_count() != self.mods.synced_active {
            self.sync_mod_context();
        }
    }

    /// 把 mod 交的配色换到猫身上。装完与重载后调，下一帧就按新配色画。
    pub(super) fn apply_mod_look(&mut self) {
        self.look = match self.mods.look() {
            Ok(Some((mod_id, look))) => {
                self.logger.info("mod", &format!("配色用 mod {mod_id} 的"));
                look
            }
            Ok(None) => Look::orange(),
            Err(note) => {
                self.logger.warn("mod", &note);
                Look::orange()
            }
        };
    }

    /// 装载报告逐条进日志（含序列帧形象包装载结果与非致命告警）。
    pub(super) fn note_mod_reports(&mut self, reports: &[ModReport]) {
        for report in reports {
            if report.ok {
                self.logger.info("mod", &format!("{} 装上了", report.id));
            } else {
                self.logger
                    .warn("mod", &format!("{} 没装上：{}", report.id, report.message));
            }
        }
        for warning in self.mods.take_sprite_warnings() {
            self.logger.warn("mod", &warning);
        }
        if let Some(mod_id) = self.mods.sprite_pack_mod_id() {
            self.logger
                .info("mod", &format!("序列帧形象包用 mod {mod_id} 的"));
        }
    }

    /// 刷一份给 mod 看的只读现状快照（严禁透传原始窗口标题与可执行文件路径）。
    pub(super) fn refresh_mod_state(&mut self) {
        let p = self.world.perception();
        let n = self.world.needs();
        let a = self.world.affect();
        let breed = self.world.breed();
        let age = (self.world.age_months() * 10.0).round() / 10.0;
        let lively = (self.world.effective_lively() * 10.0).round() / 10.0;
        let pomo = self.world.pomodoro_status(self.clock.mono());
        let focus = p
            .focus
            .as_ref()
            .map(|f| json!({"app": f.app, "category": f.category.label()}));
        let local = self.local_now().0;
        let behavior = self.world.behavior();
        *self.mods.state.borrow_mut() = json!({
            "presence": presence_key(p.presence),
            "behavior": behavior.label(),
            "behavior_key": behavior_key(behavior),
            // 不叫 local：那是 Lua 的关键字，mod 里写不出 state.local。
            "local_time": format!("{:02}:{:02}", local / 3600, local % 3600 / 60),
            "day_phase": self.world.day_phase().as_str(),
            "needs": {
                "hunger": n.hunger,
                "thirst": n.thirst,
                "fatigue": n.fatigue,
                "weight": n.weight,
                "happiness": n.happiness,
            },
            "affect": {
                "joy": (a.joy * 1000.0).round() / 1000.0,
                "fear": (a.fear * 1000.0).round() / 1000.0,
                "anger": (a.anger * 1000.0).round() / 1000.0,
            },
            "profile": {
                "breed": breed.as_str(),
                "age_months": age,
                "effective_lively": lively,
            },
            "surface": surface_key(self.world.support()),
            "do_not_disturb": self.settings.do_not_disturb,
            "pomodoro": {
                "phase": pomodoro_phase_key(pomo.phase),
                "paused": pomo.paused,
                "quiet_focus": pomo.quiet_focus,
            },
            "mood": self.world.mood(),
            "focus": focus,
            "work_minutes": self.world.work_ms() / 60_000,
        });
    }

    /// 猫要说话之前问一圈 mod。有 mod 交回一句新话就交出去，由调用方换掉屏幕上那句；
    /// 钩子里顺手交出的事在这里就做了。清洗完只剩空白的当作没改。
    pub(super) fn mod_speech(&mut self, reason: &Reason, text: &str) -> Option<String> {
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
            .map(|text| super::brain::clean_speech(&text))
            .filter(|text| !text.is_empty())
    }

    /// 构造传给 `on_speech` 的只读脱敏 `detail`；`Flavor` 额外补充脱敏微上下文（零标题/路径）。
    fn speech_detail(&self, reason: &Reason) -> Json {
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

    fn is_mod_privacy_masked(&self) -> bool {
        self.world.perception().password_focus || self.world.cover_phase() != CoverPhase::Off
    }

    fn is_mod_lifecycle_blocked(&self) -> bool {
        self.world.is_onboarding() || self.world.is_departing()
    }

    /// 内核交出一条信号，转给订阅了 signal 的 mod。
    pub(super) fn mod_signal(&mut self, signal: &Signal) {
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
    pub(super) fn mod_timers(&mut self, now: MonoMs) {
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
    pub(super) fn mod_tool(&mut self, name: &str, args: Json) -> Option<Result<usize, ModError>> {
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

    fn note_mod_failures(&mut self) {
        for error in self.mods.host.take_failures() {
            self.logger.warn("mod", &error.to_string());
        }
    }

    pub(super) fn tool_exists(&self, name: &str) -> bool {
        super::driver::BUILTIN_TOOLS.contains(&name) || self.mods.host.owns_tool(name)
    }

    /// 把 mod 交出的意图翻成内核事件或受控动作。一条失败只记日志，后面的照做。
    pub(super) fn apply_mod_intents(&mut self, source: &str, intents: Vec<Intent>) {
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
    pub(super) fn say_from_mod(&mut self, text: String, source: &str) {
        self.say_from_mod_with_kind(text, SpeechKind::Passive, source);
    }

    /// mod 让猫以指定交互档位说一句话；受生命周期/隐私捂眼门控与排队上限保护，不顶掉正在说的气泡。
    pub(super) fn say_from_mod_with_kind(&mut self, text: String, kind: SpeechKind, source: &str) {
        if self.is_mod_lifecycle_blocked() {
            return;
        }
        let text = super::brain::clean_speech(&text);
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
    pub(super) fn flush_mod_speech(&mut self) {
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

#[cfg(test)]
mod tests;
