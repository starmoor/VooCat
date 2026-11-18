//! 宿主：管 mod 的沙箱与登记结果，把工具调用、钩子、定时器派进去，把意图收出来。
//! 子模块导航：装载 `load`、拓扑优先级编排 `order`、声明式台词池 `pools`。装不上的 mod 只留一条报告，不拦别的 mod，更不拦实例。

use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    rc::Rc,
};

use mlua::{Function, Value};
use serde_json::{Value as Json, json};

use crate::{
    api::{AssetReader, HostFns, PersonaExtra, Registration, Session, install},
    error::ModError,
    intent::Intent,
    manifest::{Manifest, Permission},
    sandbox::{Sandbox, from_json},
    tool::{NAME_SEPARATOR, Tool},
};

/// 连续出错这么多次就把 mod 停到下次重载。偶尔错一次不该让整只 mod 下线，所以平安跑完一次就清零。
const MAX_FAILURES: u32 = 5;
/// 未取走的钩子/定时器错误上限，防调用方长期不调 `take_failures` 时无限增长。
const MAX_UNSAID: usize = 256;

/// 装载结果，进日志与 `voocat mod list`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModReport {
    pub id: String,
    pub ok: bool,
    pub message: String,
}

/// 钩子对一句话的处理结果。`text` 是改写后的话，None 表示维持原话。
#[derive(Debug, Default, PartialEq)]
pub struct SpeechOutcome {
    pub intents: Vec<Intent>,
    pub text: Option<String>,
}

struct Mod {
    manifest: Manifest,
    /// 随程序一起发的那份，不是从盘上装的。
    bundled: bool,
    /// 盘上 mod 的根目录（内置 mod 为 `None`），供安全读取序列帧等只读资产。
    dir: Option<PathBuf>,
    /// 可选声明式序列帧清单 `sprites.toml`。
    sprites: Option<crate::sprites::SpritePackSpec>,
    sandbox: Sandbox,
    session: Rc<RefCell<Session>>,
    registration: Rc<RefCell<Registration>>,
    failures: u32,
    /// 被停用时的原因。
    disabled: Option<String>,
}

pub struct ModHost {
    root: PathBuf,
    host: Rc<HostFns>,
    /// 编进程序的那几份，重载时还要它们。
    bundled: Vec<BundledMod>,
    /// 被记号文件停掉的 id，内置的与盘上的都在内。
    paused: Vec<String>,
    mods: Vec<Mod>,
    /// 多 mod 声明式台词/反馈合并池。
    pools: MergedPools,
    /// 合并池顺序抽样步进计数，确保连续调用即使在同一毫秒内也不会卡住同一种子。
    pool_draw_seq: u64,
    /// 钩子与定时器的回调出过的错，攒着等运行时取走去记日志。工具调用的错直接交给调用方，不进这里。
    unsaid: Vec<ModError>,
}

impl ModHost {
    /// 一个 mod 都没有的空宿主。测试与 headless 用，之后可以 `reload` 换成真的。
    pub fn empty() -> ModHost {
        ModHost {
            root: PathBuf::new(),
            host: Rc::new(HostFns {
                state: Rc::new(|| json!(null)),
                now_ms: Rc::new(|| 0),
            }),
            bundled: Vec::new(),
            paused: Vec::new(),
            mods: Vec::new(),
            pools: MergedPools::new(),
            pool_draw_seq: 0,
            unsaid: Vec::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 只读查看当前合并后的声明式台词/反馈池。
    pub fn pools(&self) -> &MergedPools {
        &self.pools
    }

    /// 按给定种子从合并台词池中确定性抽样一条台词（自动防连续重复）。
    pub fn sample_pooled_speech(&mut self, reason: &str, seed: u64) -> Option<String> {
        self.pools.sample(reason, seed).map(|e| e.text.clone())
    }

    /// 取走钩子与定时器回调出过的错。运行时每进完一次 mod 调一回，取走去记日志，
    /// 不然钩子出错只在宿主里数着，到停用为止作者什么都看不到。
    pub fn take_failures(&mut self) -> Vec<ModError> {
        std::mem::take(&mut self.unsaid)
    }

    fn record_failure(&mut self, error: ModError) {
        if self.unsaid.len() >= MAX_UNSAID {
            self.unsaid.remove(0);
        }
        self.unsaid.push(error);
    }

    /// 有没有装着这个 id 的 mod。停用的也算：它的工具调不到，报错要说是它停了，不是不认识。
    pub fn owns(&self, mod_id: &str) -> bool {
        self.mods.iter().any(|m| m.manifest.id == mod_id)
    }

    /// 这个带前缀的名字是不是哪个装着的 mod 登记过的工具。停用的 mod 也算：调它的工具时报“已停用”，不报“不认识”。
    pub fn owns_tool(&self, full_name: &str) -> bool {
        let Some((mod_id, name)) = full_name.split_once(NAME_SEPARATOR) else {
            return false;
        };
        self.mods.iter().any(|m| {
            m.manifest.id == mod_id
                && m.registration
                    .borrow()
                    .tools
                    .iter()
                    .any(|(spec, _)| spec.name == name)
        })
    }

    /// 装了几个还在干活的 mod。
    pub fn active_count(&self) -> usize {
        self.mods.iter().filter(|m| m.disabled.is_none()).count()
    }

    /// 还在干活的 mod 的下标。停用的与没有的都不算。
    fn active_index(&self, mod_id: &str) -> Option<usize> {
        self.mods
            .iter()
            .position(|m| m.manifest.id == mod_id && m.disabled.is_none())
    }

    /// 在某个 mod 的沙箱里跑一次回调。意图在回调平安跑完后才交出去，中途出错就全丢。
    fn run(
        &mut self,
        index: usize,
        what: &str,
        call: impl FnOnce(&Sandbox) -> mlua::Result<Value>,
    ) -> Result<(Value, Vec<Intent>), ModError> {
        let module = &mut self.mods[index];
        module.sandbox.arm();
        module.session.borrow_mut().intents.clear();
        let called = call(&module.sandbox);
        let value = match called {
            Ok(value) => value,
            Err(e) => {
                module.session.borrow_mut().intents.clear();
                module.failures = module.failures.saturating_add(1);
                let reason = format!(
                    "{what}出错（连续第 {} 次）：{}",
                    module.failures,
                    describe(&e)
                );
                let mut message = reason.clone();
                if out_of_memory(&e)
                    && let Err(collected) = module.sandbox.lua().gc_collect()
                {
                    message.push_str(&format!("；内存不够之后完整回收也失败了：{collected}"));
                }
                if module.failures >= MAX_FAILURES && module.disabled.is_none() {
                    message.push_str(&format!(
                        "；连续出错 {MAX_FAILURES} 次，已停用，`voocat mod reload` 后恢复"
                    ));
                    module.disabled = Some(reason);
                }
                return Err(ModError::runtime(&module.manifest.id, message));
            }
        };
        module.failures = 0;
        let intents = std::mem::take(&mut module.session.borrow_mut().intents);
        Ok((value, intents))
    }

    /// 所有活跃 mod 登记的工具，名字带 mod 前缀。
    pub fn tools(&self) -> Vec<Tool> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .flat_map(|m| {
                let registration = m.registration.borrow();
                registration
                    .tools
                    .iter()
                    .map(|(spec, _)| Tool {
                        mod_id: m.manifest.id.clone(),
                        spec: spec.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// 大模型调了一个 mod 的工具。`full_name` 是 `<mod id>__<工具名>`。
    /// 没给参数时传进去一张空表：模型省掉 `arguments` 是常事，工具体里 `args.x` 不该因此报错。
    pub fn call_tool(&mut self, full_name: &str, args: Json) -> Result<Vec<Intent>, ModError> {
        let (mod_id, name) = full_name
            .split_once(crate::tool::NAME_SEPARATOR)
            .ok_or_else(|| ModError::unknown(full_name, "这样的名字，工具名要带 mod 前缀"))?;
        let index = match self.active_index(mod_id) {
            Some(index) => index,
            None => {
                return match self.mods.iter().find(|m| m.manifest.id == mod_id) {
                    Some(module) => Err(ModError::disabled(
                        mod_id,
                        module.disabled.clone().unwrap_or_default(),
                    )),
                    None => Err(ModError::unknown(mod_id, "这个 mod")),
                };
            }
        };
        let function = self.mods[index]
            .registration
            .borrow()
            .tools
            .iter()
            .find(|(spec, _)| spec.name == name)
            .map(|(_, function)| function.clone())
            .ok_or_else(|| ModError::unknown(mod_id, format!("工具 {name}")))?;
        let what = format!("工具 {full_name}");
        let empty = json!({});
        let args = if args.is_null() { &empty } else { &args };
        self.run(index, &what, |sandbox| {
            let arg = from_json(sandbox.lua(), args)?;
            function.call::<Value>(arg)
        })
        .map(|(_, intents)| intents)
    }

    /// 猫要说话之前问一圈。第一个交回字符串的钩子说了算，后面的不再改；若无 Lua 钩子接管则从声明式台词池抽样。
    /// `detail` 是这一类话附带的字段，比如离开了多久，钩子按它挑话。
    pub fn on_speech(&mut self, reason: &str, text: &str, detail: Json) -> SpeechOutcome {
        let mut outcome = SpeechOutcome::default();
        let info = json!({"reason": reason, "text": text, "detail": detail});
        for index in 0..self.mods.len() {
            if self.mods[index].disabled.is_some() {
                continue;
            }
            let can_speak = self.mods[index].manifest.allows(Permission::Speak);
            let hooks: Vec<Function> = self.mods[index].registration.borrow().on_speech.clone();
            for hook in hooks {
                if self.mods[index].disabled.is_some() {
                    break;
                }
                let called = self.run(index, "钩子 speech", |sandbox| {
                    let arg = from_json(sandbox.lua(), &info)?;
                    let value = hook.call::<Value>(arg)?;
                    if !can_speak && let Value::String(text) = &value {
                        let line = text.to_str()?;
                        if !line.trim().is_empty() {
                            return Err(mlua::Error::RuntimeError(
                                "越权：speech 钩子交回了新话，mod.toml 的 permissions 里没有 speak"
                                    .into(),
                            ));
                        }
                    }
                    Ok(value)
                });
                match called {
                    Ok((Value::String(replacement), intents)) => {
                        let replacement = replacement
                            .to_str()
                            .map(|text| text.trim().to_string())
                            .unwrap_or_default();
                        if !replacement.is_empty() && outcome.text.is_none() {
                            outcome.text = Some(replacement);
                        }
                        outcome.intents.extend(intents);
                    }
                    Ok((_, intents)) => outcome.intents.extend(intents),
                    Err(error) => self.record_failure(error),
                }
            }
        }
        if outcome.text.is_none() && !self.pools.entries(reason).is_empty() {
            let seq = self.pool_draw_seq;
            self.pool_draw_seq = seq.wrapping_add(1);
            let seed = (self.host.now_ms)().wrapping_add(seq);
            outcome.text = self.pools.sample(reason, seed).map(|e| e.text.clone());
        }
        outcome
    }

    /// 内核交出一条值得反应的信号。`detail` 是给 mod 看的字段，比如离开了几分钟。
    pub fn on_signal(&mut self, name: &str, detail: Json) -> Vec<Intent> {
        let mut intents = Vec::new();
        let info = json!({"name": name, "detail": detail});
        for index in 0..self.mods.len() {
            if self.mods[index].disabled.is_some() {
                continue;
            }
            let hooks: Vec<Function> = self.mods[index].registration.borrow().on_signal.clone();
            for hook in hooks {
                if self.mods[index].disabled.is_some() {
                    break;
                }
                let called = self.run(index, "钩子 signal", |sandbox| {
                    let arg = from_json(sandbox.lua(), &info)?;
                    hook.call::<Value>(arg)
                });
                match called {
                    Ok((_, found)) => intents.extend(found),
                    Err(error) => self.record_failure(error),
                }
            }
        }
        intents
    }

    /// 到点的定时器跑一遍（每个定时器单次调用最多触发一次，避免 `now_ms == u64::MAX` 饱和死循环）。返回 mod id 与它交出的意图，给日志用。
    pub fn timers_due(&mut self, now_ms: u64) -> Vec<(String, Vec<Intent>)> {
        let mut out = Vec::new();
        for index in 0..self.mods.len() {
            if self.mods[index].disabled.is_some() {
                continue;
            }
            let timer_count = self.mods[index].registration.borrow().timers.len();
            for position in 0..timer_count {
                if self.mods[index].disabled.is_some() {
                    break;
                }
                let due = {
                    let mut registration = self.mods[index].registration.borrow_mut();
                    let Some(timer) = registration.timers.get_mut(position) else {
                        break;
                    };
                    if timer.next_at_ms > now_ms {
                        None
                    } else {
                        let period = timer.minutes.saturating_mul(60_000);
                        timer.next_at_ms = now_ms.saturating_add(period);
                        Some((timer.function.clone(), timer.minutes))
                    }
                };
                let Some((function, minutes)) = due else {
                    continue;
                };
                let what = format!("定时器 {minutes} 分钟");
                let called = self.run(index, &what, |_| function.call::<Value>(()));
                match called {
                    Ok((_, intents)) if !intents.is_empty() => {
                        out.push((self.mods[index].manifest.id.clone(), intents));
                    }
                    Err(error) => self.record_failure(error),
                    Ok(_) => {}
                }
            }
        }
        out
    }

    /// 各 mod 往系统提示词里加的话，按装载顺序。
    pub fn persona_extras(&self) -> Vec<PersonaExtra> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .flat_map(|m| m.registration.borrow().persona.clone())
            .collect()
    }

    /// 各 mod 的形象配色覆盖。返回 mod id 与它的 `look` 表。
    pub fn look_overrides(&self) -> Vec<(String, Json)> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .filter_map(|m| {
                let look = m.registration.borrow().look.clone();
                look.map(|look| (m.manifest.id.clone(), look))
            })
            .collect()
    }

    /// 各活跃 mod 声明的序列帧清单 `sprites.toml`，严格按 `ModHost` 编排后的加载顺序返回。
    pub fn sprite_packs(&self) -> Vec<(String, &crate::sprites::SpritePackSpec)> {
        self.mods
            .iter()
            .filter(|m| m.disabled.is_none())
            .filter_map(|m| m.sprites.as_ref().map(|spec| (m.manifest.id.clone(), spec)))
            .collect()
    }

    /// 按 mod id 与相对路径安全读取该 mod 目录下的序列帧 PNG 资产（拒绝穿越、符号链接、超 512 KiB 与非 PNG 魔数）。
    pub fn read_sprite_png(&self, mod_id: &str, rel_path: &str) -> Result<Vec<u8>, ModError> {
        let index = match self.active_index(mod_id) {
            Some(index) => index,
            None => {
                return match self.mods.iter().find(|m| m.manifest.id == mod_id) {
                    Some(module) => Err(ModError::disabled(
                        mod_id,
                        module.disabled.clone().unwrap_or_default(),
                    )),
                    None => Err(ModError::unknown(mod_id, "这个 mod")),
                };
            }
        };
        let dir = self.mods[index]
            .dir
            .as_deref()
            .ok_or_else(|| ModError::config(format!("内置 mod {mod_id} 没有盘上序列帧资产目录")))?;
        crate::sprites::read_sprite_png(dir, rel_path)
    }

    /// 给状态与 `voocat mod list` 看的清单。
    pub fn summary(&self) -> Json {
        let mods: Vec<Json> = self
            .mods
            .iter()
            .map(|m| {
                let registration = m.registration.borrow();
                json!({
                    "id": m.manifest.id,
                    "name": m.manifest.name,
                    "version": m.manifest.version,
                    "api_version": m.manifest.api_version,
                    "priority": m.manifest.priority,
                    "capabilities": m.manifest.capabilities,
                    "permissions": m.manifest.permissions,
                    "tools": registration.tools.len(),
                    "hooks": registration.on_speech.len() + registration.on_signal.len(),
                    "timers": registration.timers.len(),
                    "bundled": m.bundled,
                    "failures": m.failures,
                    "disabled": m.disabled,
                })
            })
            .collect();
        json!({
            "root": self.root,
            "mods": mods,
            "paused": self.paused,
            "bundled": self.bundled_ids(),
        })
    }
}

/// 这次回调是不是因为内存不够才失败的。错从 Lua 函数里穿过 Rust 这层回来时会被再包一层。
fn out_of_memory(error: &mlua::Error) -> bool {
    match error {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError { cause, .. } => out_of_memory(cause),
        _ => false,
    }
}

/// Lua 的错误转成一行。回调里的错误带栈回溯，压成一行才好进日志。
fn describe(error: &mlua::Error) -> String {
    let text = error.to_string();
    let line: String = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("；");
    line.chars().take(400).collect()
}

mod load;
mod order;
mod pools;

pub use load::{BundledMod, DISABLED_SUFFIX, MAX_MODS};
pub use order::{OrderCandidate, OrderIssue, OrderPlan, resolve_load_order};
pub use pools::{
    MAX_POOLS_BYTES, MergedPools, ModPools, PoolEntry, PoolLine, PoolMode, ReasonPool,
};

#[cfg(test)]
mod bundled;
#[cfg(test)]
mod cases;
#[cfg(test)]
mod gates;
#[cfg(test)]
mod tools;
#[cfg(test)]
mod v2_cases;
