//! 宿主事件派发：将工具调用、说话改写钩子、信号钩子与到点定时器派入各 mod 沙箱。

use mlua::{Function, Value};
use serde_json::{Value as Json, json};

use super::{ModHost, SpeechOutcome};
use crate::{
    error::ModError, intent::Intent, manifest::Permission, sandbox::from_json, tool::NAME_SEPARATOR,
};

impl ModHost {
    /// 大模型调了一个 mod 的工具。`full_name` 是 `<mod id>__<工具名>`。
    /// 没给参数时传进去一张空表：模型省掉 `arguments` 是常事，工具体里 `args.x` 不该因此报错。
    pub fn call_tool(&mut self, full_name: &str, args: Json) -> Result<Vec<Intent>, ModError> {
        let (mod_id, name) = full_name
            .split_once(NAME_SEPARATOR)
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
}
