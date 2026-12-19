//! 宿主接口的初始化登记绑定（`voocat.tool`、`on`、`every`、`persona`、`look`），仅在 `init.lua` 阶段有效。

use std::rc::Rc;

use mlua::{Error as LuaError, Function, Lua, Table, Value};

use super::{
    HOOKS, MAX_HOOKS_PER_EVENT, MAX_PERSONA, MAX_TIMERS, MAX_TOOLS, PersonaExtra, Shared, Timer,
};
use crate::{manifest::Permission, sandbox::to_json, tool::spec_from_value};

/// 定时器间隔的范围，分钟。
const TIMER_MIN_MINUTES: u64 = 1;
const TIMER_MAX_MINUTES: u64 = 24 * 60;

/// 往 `voocat` 表上安装仅限 `init.lua` 调用的登记接口。
pub(super) fn install_registration(
    lua: &Lua,
    api: &Table,
    shared: &Rc<Shared>,
) -> Result<(), LuaError> {
    api.raw_set(
        "tool",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |lua, table: Table| {
                shared.during_init("voocat.tool")?;
                let run: Function = table
                    .get("run")
                    .map_err(|_| LuaError::RuntimeError("voocat.tool 要给 run 函数".into()))?;
                let json = serde_json::json!({
                    "name": field_json(lua, &table, "name")?,
                    "description": field_json(lua, &table, "description")?,
                    "parameters": field_json(lua, &table, "parameters")?,
                });
                let spec = spec_from_value(&json).map_err(LuaError::RuntimeError)?;
                let mut reg = shared.registration.borrow_mut();
                shared.room("voocat.tool", reg.tools.len(), MAX_TOOLS)?;
                let taken = reg
                    .tools
                    .iter()
                    .any(|(existing, _)| existing.name == spec.name);
                if taken {
                    return Err(LuaError::RuntimeError(format!(
                        "工具 {} 登记了两遍",
                        spec.name
                    )));
                }
                reg.tools.push((spec, run));
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "on",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |_, (event, function): (String, Function)| {
                shared.during_init("voocat.on")?;
                if !HOOKS.contains(&event.as_str()) {
                    return Err(LuaError::RuntimeError(format!(
                        "voocat.on 不认识事件 {event:?}，可用：{}",
                        HOOKS.join("、")
                    )));
                }
                let mut reg = shared.registration.borrow_mut();
                if event == "speech" {
                    shared.room(
                        "voocat.on(\"speech\")",
                        reg.on_speech.len(),
                        MAX_HOOKS_PER_EVENT,
                    )?;
                    reg.on_speech.push(function);
                } else {
                    shared.room(
                        "voocat.on(\"signal\")",
                        reg.on_signal.len(),
                        MAX_HOOKS_PER_EVENT,
                    )?;
                    reg.on_signal.push(function);
                }
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "every",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |_, (minutes, function): (u64, Function)| {
                shared.during_init("voocat.every")?;
                if !(TIMER_MIN_MINUTES..=TIMER_MAX_MINUTES).contains(&minutes) {
                    return Err(LuaError::RuntimeError(format!(
                        "voocat.every 的分钟数要在 {TIMER_MIN_MINUTES} 到 {TIMER_MAX_MINUTES} 之间"
                    )));
                }
                let now = (shared.host.now_ms)();
                let period = minutes * 60_000;
                let mut timers = shared.registration.borrow_mut();
                shared.room("voocat.every", timers.timers.len(), MAX_TIMERS)?;
                timers.timers.push(Timer {
                    minutes,
                    next_at_ms: now.saturating_add(period),
                    function,
                });
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "persona",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |lua, table: Table| {
                shared.during_init("voocat.persona")?;
                let json = to_json(lua, Value::Table(table))?;
                let text = |key: &str| -> Result<String, LuaError> {
                    let value = json
                        .get(key)
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if value.chars().count() > 200 {
                        return Err(LuaError::RuntimeError(format!(
                            "voocat.persona 的 {key} 最多 200 个字"
                        )));
                    }
                    Ok(value)
                };
                let extra = PersonaExtra {
                    traits: text("traits")?,
                    style: text("style")?,
                };
                if extra.is_empty() {
                    return Err(LuaError::RuntimeError(
                        "voocat.persona 至少给 traits 或 style".into(),
                    ));
                }
                shared.room(
                    "voocat.persona",
                    shared.registration.borrow().persona.len(),
                    MAX_PERSONA,
                )?;
                shared.registration.borrow_mut().persona.push(extra);
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "look",
        lua.create_function({
            let shared = Rc::clone(shared);
            move |lua, table: Table| {
                shared.during_init("voocat.look")?;
                shared.permit(Permission::Appearance)?;
                let json = to_json(lua, Value::Table(table))?;
                shared.registration.borrow_mut().look = Some(json);
                Ok(())
            }
        })?,
    )?;
    Ok(())
}

/// 表里一个字段的 JSON 值，没写就是 null。
fn field_json(lua: &Lua, table: &Table, key: &str) -> Result<serde_json::Value, LuaError> {
    match table.get::<Value>(key)? {
        Value::Nil => Ok(serde_json::Value::Null),
        value => to_json(lua, value),
    }
}
