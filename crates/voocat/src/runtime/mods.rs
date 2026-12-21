//! mod 接线：把猫的现状递给 mod，把 mod 交出的意图翻成内核的 Event。
//! 子模块导航：键值映射 `mapping`、声明式序列帧形象包桥接 `sprites`、`App` 侧同步与快照刷新 `app_sync`、钩子派发与意图落地 `intents`。mod 自己碰不到内核，这条路是它影响猫的唯一通道。

use std::{cell::RefCell, collections::VecDeque, path::PathBuf, rc::Rc};

use serde_json::{Value as Json, json};
use whisker_core::{
    behavior::{Behavior, SpeechKind},
    time::{Clock, MonoMs},
};
#[cfg(test)]
use whisker_core::{event::Event, mind::Reason, perceive::Signal, stats::Action};
use whisker_llm::ToolDef;
#[cfg(test)]
use whisker_mod::Intent;
use whisker_mod::{HostFns, ModHost, ModReport, PersonaExtra};
use whisker_render::{cat::Look, sprite_pack::SpritePack};

mod app_sync;
mod intents;
mod mapping;
mod sprites;
#[cfg(test)]
use mapping::signal_detail;
use mapping::{pomodoro_phase_key, presence_key, reason_detail, surface_key};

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
    /// 最近一次加载/重载检测到已启用外部 mod 目录消失时产生的告警。
    missing_warnings: Vec<String>,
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
        let missing_warnings = collect_missing_warnings(&host);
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
                missing_warnings,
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
            missing_warnings: Vec::new(),
        }
    }

    pub(super) fn reload(&mut self) -> Vec<ModReport> {
        let reports = self.host.reload();
        self.failed = failures(&reports);
        self.queued_speech.clear();
        let (sprite_pack, sprite_warnings) = sprites::load_sprite_pack(&self.host);
        self.sprite_pack = sprite_pack;
        self.sprite_warnings = sprite_warnings;
        self.missing_warnings = collect_missing_warnings(&self.host);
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

    /// 取走最近一次加载/重载检测到的外部 mod 缺失告警。
    pub(super) fn take_missing_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.missing_warnings)
    }

    /// 第一个交了配色且用得上的 mod 说了算；在当前品种基础外观 `base` 上叠加覆写。用不上的记一句，mod 照常用。
    pub(super) fn look(&self, base: Look) -> Result<Option<(String, Look)>, String> {
        let Some((mod_id, table)) = self.host.look_overrides().into_iter().next() else {
            return Ok(None);
        };
        match base.with_overrides(&table) {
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

    /// 返回随程序编入的内置 mod 标识列表。
    pub(super) fn bundled_ids(&self) -> Vec<&'static str> {
        self.host.bundled_ids()
    }
}

fn failures(reports: &[ModReport]) -> Vec<ModReport> {
    reports
        .iter()
        .filter(|report| !report.ok)
        .cloned()
        .collect()
}

fn collect_missing_warnings(host: &ModHost) -> Vec<String> {
    match host.sync_known_enabled() {
        Ok(missing) => missing
            .into_iter()
            .map(|id| format!("已启用的外部 mod {id} 目录已不存在（且无 .disabled 记号），疑似被外部移除；已从已知列表清除"))
            .collect(),
        Err(e) => vec![format!("同步已知外部 mod 列表失败：{e}")],
    }
}

#[cfg(test)]
mod tests;
