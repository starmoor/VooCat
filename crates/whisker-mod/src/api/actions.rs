//! 沙箱运行期动作与查询接口：绑定 say、act、micro、set_reminder、remember、state、read 与私有 kv。

use std::{cell::RefCell, rc::Rc};

use mlua::{Error as LuaError, Lua, Table, Value};

use crate::{
    intent::{Action, Intent, SpeechKindTag, normalize_micro_id},
    kv::KvStore,
    manifest::Permission,
    sandbox::{from_json, to_json},
};

use super::Shared;

pub(super) fn install_runtime(lua: &Lua, api: &Table, shared: &Rc<Shared>) -> Result<(), LuaError> {
    api.raw_set(
        "say",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |_, (text, kind): (String, Option<String>)| {
                shared.begin(Permission::Speak)?;
                let text = text.trim();
                if text.is_empty() || text.chars().count() > 200 {
                    return Err(LuaError::RuntimeError(
                        "voocat.say 的话要有内容，最多 200 个字".into(),
                    ));
                }
                match kind {
                    None => shared.push(Intent::Say {
                        text: text.to_string(),
                    }),
                    Some(raw_kind) => {
                        let kind = SpeechKindTag::parse(&raw_kind).ok_or_else(|| {
                            LuaError::RuntimeError(format!(
                                "voocat.say 不认识气泡档位 {raw_kind:?}，可用 passive、interactive、ack"
                            ))
                        })?;
                        shared.push(Intent::SayWithKind {
                            text: text.to_string(),
                            kind,
                        })
                    }
                }
            }
        })?,
    )?;
    api.raw_set(
        "act",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |_, name: String| {
                shared.begin(Permission::Act)?;
                let action = Action::parse(name.trim()).ok_or_else(|| {
                    LuaError::RuntimeError(format!(
                        "voocat.act 不认识 {name:?}，可用 stretch、pounce、drink、eat"
                    ))
                })?;
                shared.push(Intent::Act { action })
            }
        })?,
    )?;
    api.raw_set(
        "micro",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |_, name: String| {
                shared.begin(Permission::Act)?;
                let id = normalize_micro_id(&name).ok_or_else(|| {
                    LuaError::RuntimeError(format!(
                        "voocat.micro 不认识微动作 {name:?}，请使用内置微动作白名单"
                    ))
                })?;
                shared.push(Intent::Micro { id: id.to_string() })
            }
        })?,
    )?;
    api.raw_set(
        "set_reminder",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |lua, table: Table| {
                shared.begin(Permission::Reminders)?;
                let json = to_json(lua, Value::Table(table))?;
                shared.push(reminder_from_json(&json)?)
            }
        })?,
    )?;
    api.raw_set(
        "remember",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |_, note: String| {
                shared.begin(Permission::Memory)?;
                let note = note.trim();
                if note.is_empty() || note.chars().count() > 200 {
                    return Err(LuaError::RuntimeError(
                        "voocat.remember 要记的事要有内容，最多 200 个字".into(),
                    ));
                }
                shared.push(Intent::Remember {
                    note: note.to_string(),
                })
            }
        })?,
    )?;
    api.raw_set(
        "state",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |lua, ()| {
                shared.begin(Permission::State)?;
                from_json(lua, &(shared.host.state)())
            }
        })?,
    )?;
    api.raw_set(
        "read",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |lua, name: String| {
                shared.begin(Permission::Assets)?;
                let bytes = (shared.read_asset)(name.trim())
                    .map_err(|e| LuaError::RuntimeError(format!("voocat.read {}", e)))?;
                lua.create_string(&bytes)
            }
        })?,
    )?;
    api.raw_set("kv", build_kv_table(lua, Rc::clone(&shared.kv))?)?;
    Ok(())
}

fn build_kv_table(lua: &Lua, kv: Rc<RefCell<KvStore>>) -> Result<Table, LuaError> {
    let tbl = lua.create_table()?;
    tbl.raw_set(
        "get",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |_, key: String| {
                kv.borrow()
                    .get(&key)
                    .map(|opt| opt.map(str::to_string))
                    .map_err(LuaError::RuntimeError)
            }
        })?,
    )?;
    tbl.raw_set(
        "set",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |_, (key, value): (String, String)| {
                kv.borrow_mut()
                    .set(&key, &value)
                    .map_err(LuaError::RuntimeError)
            }
        })?,
    )?;
    tbl.raw_set(
        "delete",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |_, key: String| kv.borrow_mut().delete(&key).map_err(LuaError::RuntimeError)
        })?,
    )?;
    tbl.raw_set(
        "keys",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |lua, ()| {
                let keys = kv.borrow().keys();
                let out = lua.create_table()?;
                for (i, k) in keys.into_iter().enumerate() {
                    out.raw_set(i + 1, k)?;
                }
                Ok(out)
            }
        })?,
    )?;
    Ok(tbl)
}

/// `{"text": 话, "every_minutes": 分钟, "from": "9:00", "to": "18:00"}` 转成意图。字段错了说清是哪个。
fn reminder_from_json(json: &serde_json::Value) -> Result<Intent, LuaError> {
    let bad = |message: &str| LuaError::RuntimeError(format!("voocat.set_reminder {message}"));
    let text = json
        .get("text")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| bad("要给 text"))?;
    if text.chars().count() > 80 {
        return Err(bad("的话最多 80 个字"));
    }
    let minutes = json
        .get("every_minutes")
        .and_then(serde_json::Value::as_u64)
        .filter(|m| (5..=1440).contains(m))
        .ok_or_else(|| bad("的 every_minutes 要在 5 到 1440 之间"))?;
    let clock = |key: &str| -> Result<Option<u32>, LuaError> {
        match json.get(key).and_then(serde_json::Value::as_str) {
            None => Ok(None),
            Some(text) => parse_clock(text.trim())
                .map(Some)
                .ok_or_else(|| bad(&format!("的 {key} 不是 9:00 这样的时间"))),
        }
    };
    let from = clock("from")?;
    let to = clock("to")?;
    if from.is_some() != to.is_some() {
        return Err(bad("的 from 与 to 要一起给"));
    }
    Ok(Intent::SetReminder {
        text: text.to_string(),
        every_minutes: minutes,
        from,
        to,
    })
}

/// `9:05` 换成自零点起的秒数。只认 24 小时制。
fn parse_clock(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.is_empty() || hours.len() > 2 || minutes.len() != 2 {
        return None;
    }
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60)
}
