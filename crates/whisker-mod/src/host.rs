//! 宿主：从 mods 目录装 mod，管它们的沙箱与登记结果，把工具调用、钩子、定时器派进去，
//! 把意图收出来。装不上的 mod 只留一条报告，不拦别的 mod，更不拦实例。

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
/// 入口脚本的大小上限。
const MAX_ENTRY_BYTES: u64 = 256 * 1024;
/// 一个实例最多装几个 mod。每个 mod 一个 Lua 状态，各自登记多少另有上限，乘起来才是主循环一拍要跑的量。
/// 按目录名排序取前几个，装哪些不随读盘顺序变。
pub const MAX_MODS: usize = 32;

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
    mods: Vec<Mod>,
    /// 钩子与定时器的回调出过的错，攒着等运行时取走去记日志。工具调用的错直接交给调用方，不进这里。
    unsaid: Vec<ModError>,
}

impl ModHost {
    /// 从 `root` 下的每个子目录装一个 mod。目录名必须等于清单里的 id。
    /// 返回宿主与每个 mod 的装载报告，报告只用来记日志，装不上几个都不算失败。
    pub fn load(root: impl Into<PathBuf>, host: Rc<HostFns>) -> (ModHost, Vec<ModReport>) {
        let mut me = ModHost {
            root: root.into(),
            host,
            mods: Vec::new(),
            unsaid: Vec::new(),
        };
        let reports = me.load_all();
        (me, reports)
    }

    /// 一个 mod 都没有的空宿主。测试与 headless 用，之后可以 `reload` 换成真的。
    pub fn empty() -> ModHost {
        ModHost {
            root: PathBuf::new(),
            host: Rc::new(HostFns {
                state: Rc::new(|| json!(null)),
                now_ms: Rc::new(|| 0),
            }),
            mods: Vec::new(),
            unsaid: Vec::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 只装 `dir` 这一个 mod，看它登记了什么。给 `voocat mod check` 用：作者写完一个 mod，
    /// 不用起实例就能知道装不装得上、工具与钩子的描述对不对。
    pub fn check(dir: &Path) -> Result<Json, String> {
        let Some(parent) = dir.parent() else {
            return Err(format!("{} 没有上级目录", dir.display()));
        };
        let wanted = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        // 只装这一个。装整个上级目录的话，旁边别的 mod 的 init.lua 也会在“检查”时跑一遍。
        // 目录名按磁盘上的真实写法找：大小写不敏感的文件系统上，用户敲错大小写也能对上，
        // 对上之后照样拿真实写法去比清单里的 id，与实例装载时的判断一致。
        let real = real_entry(parent, &wanted)?;
        let mut me = ModHost {
            root: parent.to_path_buf(),
            host: Rc::new(HostFns {
                state: Rc::new(|| json!({})),
                now_ms: Rc::new(|| 0),
            }),
            mods: Vec::new(),
            unsaid: Vec::new(),
        };
        me.load_one(&real)?;
        let module = &me.mods[0];
        let registration = module.registration.borrow();
        Ok(json!({
            "id": module.manifest.id,
            "name": module.manifest.name,
            "version": module.manifest.version,
            "permissions": module.manifest.permissions,
            "budget": module.manifest.budget.clamped(),
            "tools": registration
                .tools
                .iter()
                .map(|(spec, _)| json!({
                    "name": format!("{}{NAME_SEPARATOR}{}", module.manifest.id, spec.name),
                    "description": spec.description,
                    "parameters": spec.parameters,
                }))
                .collect::<Vec<Json>>(),
            "hooks": {
                "speech": registration.on_speech.len(),
                "signal": registration.on_signal.len(),
            },
            "timers": registration.timers.iter().map(|t| t.minutes).collect::<Vec<u64>>(),
            "persona": registration.persona,
        }))
    }

    /// 取走钩子与定时器回调出过的错。运行时每进完一次 mod 调一回，取走去记日志，
    /// 不然钩子出错只在宿主里数着，到停用为止作者什么都看不到。
    pub fn take_failures(&mut self) -> Vec<ModError> {
        std::mem::take(&mut self.unsaid)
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

    /// 重新读盘。重载后各 mod 的定时器从头计时，连续出错计数清零。
    pub fn reload(&mut self) -> Vec<ModReport> {
        self.load_all()
    }

    fn load_all(&mut self) -> Vec<ModReport> {
        self.mods.clear();
        let mut reports = Vec::new();
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            // 没有 mods 目录是常态，不是错。
            Err(e) if e.kind() == io::ErrorKind::NotFound => return reports,
            Err(e) => {
                reports.push(ModReport {
                    id: self.root.display().to_string(),
                    ok: false,
                    message: format!("mods 目录读不出来：{e}"),
                });
                return reports;
            }
        };
        // 目录顺序按名字排，钩子的先后才稳定。以点开头的目录与 macOS 压缩包带出来的 __MACOSX 不是 mod：
        // id 不能以点或下划线开头，把它们当 mod 报“没装上”只会淹掉真正的原因。
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.is_dir()
                    && !path
                        .file_name()
                        .map(|name| {
                            let name = name.to_string_lossy();
                            name.starts_with('.') || name == "__MACOSX"
                        })
                        .unwrap_or(false)
            })
            .collect();
        dirs.sort();
        for dir in dirs {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if self.mods.len() >= MAX_MODS {
                reports.push(ModReport {
                    id: name,
                    ok: false,
                    message: format!(
                        "mod 太多了，一个实例最多装 {MAX_MODS} 个，按目录名排序取前 {MAX_MODS} 个"
                    ),
                });
                continue;
            }
            match self.load_one(&dir) {
                Ok(id) => reports.push(ModReport {
                    id,
                    ok: true,
                    message: String::new(),
                }),
                Err(message) => reports.push(ModReport {
                    id: name,
                    ok: false,
                    message,
                }),
            }
        }
        reports
    }

    fn load_one(&mut self, dir: &Path) -> Result<String, String> {
        let manifest = crate::manifest::load(dir).map_err(|e| e.to_string())?;
        let dir_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if dir_name != manifest.id {
            return Err(format!(
                "目录名 {dir_name} 与清单里的 id {} 不一致",
                manifest.id
            ));
        }
        if self.mods.iter().any(|m| m.manifest.id == manifest.id) {
            return Err("同一个 id 装了两遍".into());
        }
        let entry_path = dir.join(&manifest.entry);
        let meta = std::fs::metadata(&entry_path)
            .map_err(|e| format!("{} 读不出来：{e}", manifest.entry))?;
        if meta.len() > MAX_ENTRY_BYTES {
            return Err(format!(
                "{} 有 {} 字节，超过 {}",
                manifest.entry,
                meta.len(),
                MAX_ENTRY_BYTES
            ));
        }
        let entry = std::fs::read_to_string(&entry_path)
            .map_err(|e| format!("{} 读不出来：{e}", manifest.entry))?;
        let sandbox =
            Sandbox::new(manifest.budget.clamped()).map_err(|e| format!("Lua 沙箱起不来：{e}"))?;
        let asset_dir = dir.to_path_buf();
        let read_asset: AssetReader = Rc::new(move |name| crate::assets::read(&asset_dir, name));
        let state = install(
            sandbox.lua(),
            manifest.permissions.clone(),
            Rc::clone(&self.host),
            read_asset,
        )
        .map_err(|e| format!("宿主接口装不上：{e}"))?;
        sandbox.arm();
        sandbox
            .lua()
            .load(&entry)
            .set_name(manifest.entry.clone())
            .exec()
            .map_err(|e| format!("{} 跑不起来：{}", manifest.entry, describe(&e)))?;
        // 登记期到此为止。之后回调里交出的意图才会被收。
        *state.session.borrow_mut() = Session {
            registering: false,
            intents: Vec::new(),
        };
        let id = manifest.id.clone();
        self.mods.push(Mod {
            manifest,
            sandbox,
            session: state.session,
            registration: state.registration,
            failures: 0,
            disabled: None,
        });
        Ok(id)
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
                module.failures += 1;
                let reason = format!(
                    "{what}出错（连续第 {} 次）：{}",
                    module.failures,
                    describe(&e)
                );
                let mut message = reason.clone();
                // Lua 5.4.9 在内存上限上报过一次内存不够之后，紧急回收就不再收走垃圾，直到有一次正常的 GC 步骤：
                // 接下来的大块分配接着报内存不够，一次越线连成好几次失败。2026-12-15 实测，不挂钩子、不包装的
                // 原味 mlua 也一样。这里已经不在 Lua 里跑，做一次完整回收是安全的。
                if out_of_memory(&e)
                    && let Err(collected) = module.sandbox.lua().gc_collect()
                {
                    message.push_str(&format!("；内存不够之后完整回收也失败了：{collected}"));
                }
                // 到线的那一次在报错里说清已经停用，日志里才找得到是哪一句把它停掉的。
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

    /// 猫要说话之前问一圈。第一个交回字符串的钩子说了算，后面的不再改。
    pub fn on_speech(&mut self, reason: &str, text: &str) -> SpeechOutcome {
        let mut outcome = SpeechOutcome::default();
        let info = json!({"reason": reason, "text": text});
        for index in 0..self.mods.len() {
            if self.mods[index].disabled.is_some() {
                continue;
            }
            let can_speak = self.mods[index].manifest.allows(Permission::Speak);
            let hooks: Vec<Function> = self.mods[index].registration.borrow().on_speech.clone();
            for hook in hooks {
                // 前面那个钩子把它停用了，剩下的不再跑。
                if self.mods[index].disabled.is_some() {
                    break;
                }
                let called = self.run(index, "钩子 speech", |sandbox| {
                    let arg = from_json(sandbox.lua(), &info)?;
                    let value = hook.call::<Value>(arg)?;
                    // 交回一句新话等于让猫说话，与 voocat.say 一样要 speak。不查的话什么权限都不声明的 mod
                    // 也能把任意一句话放进猫嘴里。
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
                    Err(error) => self.unsaid.push(error),
                }
            }
        }
        outcome
    }

    /// 内核交出一条值得反应的信号。`detail` 是给 mod 看的字段，比如离开了几分钟。
    pub fn on_signal(&mut self, name: &str, detail: Json) -> Vec<Intent> {
        let mut intents = Vec::new();
        for index in 0..self.mods.len() {
            if self.mods[index].disabled.is_some() {
                continue;
            }
            let hooks: Vec<Function> = self.mods[index].registration.borrow().on_signal.clone();
            for hook in hooks {
                if self.mods[index].disabled.is_some() {
                    break;
                }
                let info = json!({"name": name, "detail": detail});
                let called = self.run(index, "钩子 signal", |sandbox| {
                    let arg = from_json(sandbox.lua(), &info)?;
                    hook.call::<Value>(arg)
                });
                match called {
                    Ok((_, found)) => intents.extend(found),
                    Err(error) => self.unsaid.push(error),
                }
            }
        }
        intents
    }

    /// 到点的定时器跑一遍。返回 mod id 与它交出的意图，给日志用。
    pub fn timers_due(&mut self, now_ms: u64) -> Vec<(String, Vec<Intent>)> {
        let mut out = Vec::new();
        for index in 0..self.mods.len() {
            if self.mods[index].disabled.is_some() {
                continue;
            }
            loop {
                if self.mods[index].disabled.is_some() {
                    break;
                }
                let due = {
                    let registration = self.mods[index].registration.borrow();
                    match registration
                        .timers
                        .iter()
                        .position(|timer| timer.next_at_ms <= now_ms)
                    {
                        Some(position) => Some((
                            registration.timers[position].function.clone(),
                            registration.timers[position].minutes * 60_000,
                            position,
                        )),
                        None => None,
                    }
                };
                let Some((function, period, position)) = due else {
                    break;
                };
                // 先把下次时刻往后推再跑回调，回调出错也不会每拍都重试同一个定时器。
                self.mods[index].registration.borrow_mut().timers[position].next_at_ms =
                    now_ms + period;
                let what = format!("定时器 {} 分钟", period / 60_000);
                let called = self.run(index, &what, |_| function.call::<Value>(()));
                match called {
                    Ok((_, intents)) if !intents.is_empty() => {
                        out.push((self.mods[index].manifest.id.clone(), intents));
                    }
                    Err(error) => self.unsaid.push(error),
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
                    "permissions": m.manifest.permissions,
                    "tools": registration.tools.len(),
                    "hooks": registration.on_speech.len() + registration.on_signal.len(),
                    "timers": registration.timers.len(),
                    "failures": m.failures,
                    "disabled": m.disabled,
                })
            })
            .collect();
        json!({"root": self.root, "mods": mods})
    }
}

/// `parent` 下叫 `wanted` 的目录，交回磁盘上真实写法的路径。先原样比，比不上再不分大小写比。
fn real_entry(parent: &Path, wanted: &str) -> Result<PathBuf, String> {
    let entries =
        std::fs::read_dir(parent).map_err(|e| format!("{} 读不出来：{e}", parent.display()))?;
    let mut folded = None;
    for entry in entries.filter_map(|entry| entry.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == wanted {
            return Ok(entry.path());
        }
        if name.eq_ignore_ascii_case(wanted) && folded.is_none() {
            folded = Some(entry.path());
        }
    }
    match folded {
        Some(path) => Ok(path),
        None => Err(format!("{} 里没有 {}", parent.display(), wanted)),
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

#[cfg(test)]
mod cases;
#[cfg(test)]
mod gates;
