//! mod 接线：把猫的现状递给 mod，把 mod 交出的意图翻成内核的 Event。
//! mod 自己碰不到内核，这条路是它影响猫的唯一通道。

use std::{cell::RefCell, collections::VecDeque, path::PathBuf, rc::Rc};

use serde_json::{Value as Json, json};
use whisker_core::{
    behavior::Behavior,
    event::Event,
    mind::{Reason, SpeakTier},
    perceive::{Lifecycle, Presence, Signal},
    stats::Action,
    time::{Clock, MonoMs},
};
use whisker_llm::ToolDef;
use whisker_mod::{HostFns, Intent, ModError, ModHost, ModReport, NAME_SEPARATOR, PersonaExtra};
use whisker_render::cat::Look;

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
    /// 猫正在说话时排队的 mod 的话，连带是谁让说的。
    queued_speech: VecDeque<(String, String)>,
    /// 上次同步给大模型时还在干活的 mod 数。变了说明有 mod 中途被停用，工具表要重同步。
    synced_active: usize,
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
        (
            Mods {
                host,
                state,
                last_timer_poll: MonoMs(0),
                failed,
                queued_speech: VecDeque::new(),
                synced_active: 0,
            },
            reports,
        )
    }

    /// 排着队的 mod 的话，先排的在前，测试用。
    #[cfg(test)]
    pub(super) fn queued(&self) -> Vec<String> {
        self.queued_speech
            .iter()
            .map(|(text, _)| text.clone())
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
        }
    }

    pub(super) fn reload(&mut self) -> Vec<ModReport> {
        let reports = self.host.reload();
        self.failed = failures(&reports);
        // 排着的话是旧的那批 mod 让说的，mod 换过了就不该再说出来。
        self.queued_speech.clear();
        reports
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

    /// 还在干活的 mod 数变了就重同步。mod 连续出错被停用后，它的工具要从工具表里走，
    /// 不然模型还看得见、调了只换来一句报错。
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

    /// 装载报告逐条进日志。
    pub(super) fn note_mod_reports(&mut self, reports: &[ModReport]) {
        for report in reports {
            if report.ok {
                self.logger.info("mod", &format!("{} 装上了", report.id));
            } else {
                self.logger
                    .warn("mod", &format!("{} 没装上：{}", report.id, report.message));
            }
        }
    }

    /// 刷一份给 mod 看的现状。每次进 mod 之前调，mod 读到的是进之前那一刻。
    fn refresh_mod_state(&mut self) {
        let p = self.world.perception();
        let n = self.world.needs();
        let focus = p
            .focus
            .as_ref()
            .map(|f| json!({"app": f.app, "category": f.category.label()}));
        let local = self.local_now().0;
        *self.mods.state.borrow_mut() = json!({
            "presence": presence_key(p.presence),
            "behavior": self.world.behavior().label(),
            // 不叫 local：那是 Lua 的关键字，mod 里写不出 state.local。
            "local_time": format!("{:02}:{:02}", local / 3600, local % 3600 / 60),
            "needs": {
                "hunger": n.hunger,
                "thirst": n.thirst,
                "fatigue": n.fatigue,
                "weight": n.weight,
                "happiness": n.happiness,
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
        let outcome = self
            .mods
            .host
            .on_speech(reason.key(), text, reason_detail(reason));
        self.note_mod_failures();
        self.sync_mods_if_disabled_changed();
        let mut intents = outcome.intents;
        if reason.speak_tier() == SpeakTier::Flavor {
            intents.retain(|intent| !matches!(intent, Intent::Say { .. } | Intent::Act { .. }));
        }
        self.apply_mod_intents("钩子 speech", intents);
        outcome
            .text
            .map(|text| super::brain::clean_speech(&text))
            .filter(|text| !text.is_empty())
    }

    /// 内核交出一条信号，转给订阅了 signal 的 mod。
    pub(super) fn mod_signal(&mut self, signal: &Signal) {
        if !self.mods.has_active() {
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
        if !self.mods.has_active() {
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

    /// 把宿主攒下的回调错误记进日志。进完一次 mod 调一回，钩子出错才不会悄悄没了。
    fn note_mod_failures(&mut self) {
        for error in self.mods.host.take_failures() {
            self.logger.warn("mod", &error.to_string());
        }
    }

    /// 这个名字是不是一个调得到的工具：猫自带的，或者哪个装着的 mod 登记过的。
    /// 停用的 mod 也算数：让它走到 mod 那条路上，报出来的是“已停用”和原因，不是“不认识”。
    pub(super) fn tool_exists(&self, name: &str) -> bool {
        super::driver::BUILTIN_TOOLS.contains(&name) || self.mods.host.owns_tool(name)
    }

    /// 把 mod 交出的意图翻成内核事件。一条失败只记日志，后面的照做。
    pub(super) fn apply_mod_intents(&mut self, source: &str, intents: Vec<Intent>) {
        for intent in intents {
            match intent {
                Intent::Say { text } => self.say_from_mod(text, source),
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

    /// mod 让猫说一句话。猫正在说话就排到它说完：定时器到点时气泡里多半是别的提醒，
    /// 顶掉它等于那句提醒只闪了一下。
    fn say_from_mod(&mut self, text: String, source: &str) {
        let text = super::brain::clean_speech(&text);
        if text.is_empty() {
            return;
        }
        let now = self.clock.mono();
        if self.world.speech(now).is_none() {
            self.world.say(text, now, MOD_SPEECH_MS);
            return;
        }
        if self.mods.queued_speech.len() >= SPEECH_QUEUE_CAP {
            self.logger
                .warn("mod", &format!("{source}：猫的话排满了，丢掉一句 {text}"));
            return;
        }
        self.mods
            .queued_speech
            .push_back((text, source.to_string()));
    }

    /// 气泡空出来就把排队的 mod 的话按先后说出去。每拍调一次。
    pub(super) fn flush_mod_speech(&mut self) {
        while self.world.speech(self.clock.mono()).is_none()
            && let Some((text, _)) = self.mods.queued_speech.pop_front()
        {
            self.world.say(text, self.clock.mono(), MOD_SPEECH_MS);
        }
    }
}

/// 这一类话附带的字段，给钩子挑话用：离开了多久、哪一条提醒、主人做了什么。
fn reason_detail(reason: &Reason) -> Json {
    match reason {
        Reason::Returned { minutes, .. } | Reason::Resumed { minutes, .. } => {
            json!({"minutes": minutes})
        }
        Reason::WorkStreak { minutes } => json!({"minutes": minutes}),
        Reason::Reminder { id } => json!({"id": id}),
        Reason::Petted { action } => json!({"action": action_key(*action)}),
        _ => json!({}),
    }
}

fn action_key(action: Action) -> &'static str {
    match action {
        Action::Eat => "eat",
        Action::Drink => "drink",
        Action::Play => "play",
        Action::Snack => "snack",
        Action::Pet => "pet",
        Action::Stretch => "stretch",
    }
}

fn presence_key(presence: Presence) -> &'static str {
    match presence {
        Presence::Active => "active",
        Presence::Idle => "idle",
        Presence::Away => "away",
        Presence::Locked => "locked",
        Presence::Disconnected => "disconnected",
    }
}

/// 信号给 mod 看的名字与字段。
fn signal_detail(signal: &Signal) -> (&'static str, Json) {
    match signal {
        Signal::PresenceChanged { from, to } => (
            "presence",
            json!({"from": presence_key(*from), "to": presence_key(*to)}),
        ),
        Signal::Returned(away) => (
            "returned",
            json!({"minutes": away.back.0.saturating_sub(away.left.0) / 60_000}),
        ),
        Signal::FocusCategoryChanged { from, to } => (
            "focus",
            json!({
                "from": from.map(|c| c.label()),
                "to": to.label(),
            }),
        ),
        Signal::WorkStreak(minutes) => ("work_streak", json!({"minutes": minutes})),
        Signal::Resumed { slept_ms } => ("resumed", json!({"minutes": slept_ms / 60_000})),
        Signal::Booted => ("booted", json!({})),
        Signal::Session(event) => (
            "session",
            json!({"event": match event {
                Lifecycle::Lock => "lock",
                Lifecycle::Unlock => "unlock",
                Lifecycle::RemoteConnect => "connect",
                Lifecycle::RemoteDisconnect => "disconnect",
                Lifecycle::Suspend => "suspend",
                Lifecycle::Resume => "resume",
                Lifecycle::Boot => "boot",
            }}),
        ),
    }
}

#[cfg(test)]
mod cases {
    use whisker_core::mind::FlavorReason;

    use super::*;
    use whisker_core::mind::Back;

    #[test]
    fn every_reason_has_its_own_key_a_mod_can_match() {
        let reasons = [
            Reason::Returned {
                minutes: 1,
                back: Back::Lunch,
            },
            Reason::Returned {
                minutes: 1,
                back: Back::Dinner,
            },
            Reason::Returned {
                minutes: 300,
                back: Back::Long,
            },
            Reason::Returned {
                minutes: 1,
                back: Back::Short,
            },
            Reason::WorkStreak { minutes: 15 },
            Reason::Resumed { minutes: 60 },
            Reason::Water,
            Reason::Morning,
            Reason::Reminder { id: "r1".into() },
            Reason::Hungry,
            Reason::Thirsty,
            Reason::Petted {
                action: Action::Pet,
            },
            Reason::Flavor(FlavorReason::HeldCalm),
            Reason::Flavor(FlavorReason::HeldStruggle),
            Reason::Flavor(FlavorReason::Dropped),
            Reason::Flavor(FlavorReason::Sneeze),
            Reason::Flavor(FlavorReason::Stumble),
            Reason::Flavor(FlavorReason::TailGlance),
            Reason::Flavor(FlavorReason::TypeMash),
            Reason::Flavor(FlavorReason::GroomPause),
            Reason::Flavor(FlavorReason::Groom),
            Reason::Flavor(FlavorReason::Yawn),
        ];
        let keys: Vec<_> = reasons.iter().map(Reason::key).collect();
        assert_eq!(
            keys,
            [
                "returned_lunch",
                "returned_dinner",
                "returned_long",
                "returned",
                "work_streak",
                "resumed",
                "water",
                "morning",
                "reminder",
                "hungry",
                "thirsty",
                "petted",
                "held_calm",
                "held_struggle",
                "dropped",
                "sneeze",
                "stumble",
                "tail_glance",
                "type_mash",
                "groom_pause",
                "groom",
                "yawn"
            ]
        );
        // 两类原因不能撞名，否则默认台词的 mod 会把话配错。
        for (index, key) in keys.iter().enumerate() {
            assert!(!keys[..index].contains(key), "{key}");
        }
        assert_eq!(presence_key(Presence::Active), "active");
        assert_eq!(presence_key(Presence::Disconnected), "disconnected");
    }

    #[test]
    fn signal_details_carry_the_minutes_mods_need() {
        let (_, returned) =
            signal_detail(&Signal::Returned(Box::new(whisker_core::perceive::Away {
                left: whisker_core::time::UnixMs(1_000),
                back: whisker_core::time::UnixMs(95 * 60_000 + 1_000),
            })));
        assert_eq!(returned, json!({"minutes": 95}));
        let (name, resumed) = signal_detail(&Signal::Resumed {
            slept_ms: 3 * 3_600_000 + 59_999,
        });
        assert_eq!(name, "resumed");
        assert_eq!(resumed, json!({"minutes": 180}));
        let (name, session) = signal_detail(&Signal::Session(Lifecycle::RemoteDisconnect));
        assert_eq!(name, "session");
        assert_eq!(session, json!({"event": "disconnect"}));
        let (name, booted) = signal_detail(&Signal::Booted);
        assert_eq!(name, "booted");
        assert_eq!(booted, json!({}));
    }
}
