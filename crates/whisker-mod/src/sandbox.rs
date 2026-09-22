//! Lua 沙箱：白名单标准库、指令预算、内存上限。一个 mod 一个实例，全局表互相看不见。
//! 不放 coroutine：指令预算的 hook 按线程挂，mod 自己开协程就绕过去了。

use std::{cell::Cell, rc::Rc};

use mlua::{Error as LuaError, HookTriggers, Lua, LuaOptions, StdLib, Value, VmState};

use crate::manifest::Budget;

/// 每这么多条指令查一次预算。再小开销明显，再大一次回调最多多跑这么多条才停。
const TICK_INSTRUCTIONS: u32 = 10_000;
/// 预算用完时 Lua 报错里的话。运行时靠它区分“mod 写错了”与“mod 跑飞了”。
pub const BUDGET_MESSAGE: &str = "指令预算用完，这次回调作废";
/// 模式匹配的字符串上限。Lua 的模式匹配是 C 里跑的，病态模式配长文本能卡住主循环，
/// 指令 hook 在 C 代码里不响，所以只能在入口处限长。
const PATTERN_SUBJECT_LIMIT: usize = 8192;

pub struct Sandbox {
    lua: Lua,
    /// 还剩几拍预算。
    left: Rc<Cell<u64>>,
    ticks: u64,
}

impl Sandbox {
    pub fn new(budget: Budget) -> Result<Sandbox, LuaError> {
        // 不给 io、os、package、debug。mlua 的 ALL_SAFE 仍带着 io 与 os.execute，2026-12-15 实测。
        let libs = StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        lua.set_memory_limit(budget.memory_mb as usize * 1024 * 1024)?;
        let ticks = (budget.instructions / u64::from(TICK_INSTRUCTIONS)).max(1);
        let left = Rc::new(Cell::new(ticks));
        let counter = Rc::clone(&left);
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(TICK_INSTRUCTIONS),
            move |_, _| {
                let n = counter.get();
                if n == 0 {
                    return Err(LuaError::RuntimeError(BUDGET_MESSAGE.into()));
                }
                counter.set(n - 1);
                Ok(VmState::Continue)
            },
        )?;
        cap_pattern_functions(&lua)?;
        Ok(Sandbox { lua, left, ticks })
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// 进一段 mod 代码之前把预算拨满。每次回调各算各的，上一次没用完的不结转。
    pub fn arm(&self) {
        self.left.set(self.ticks);
    }
}

/// 给 `string.find`、`match`、`gmatch`、`gsub` 套一层：被查找的字符串太长就不给查。
fn cap_pattern_functions(lua: &Lua) -> Result<(), LuaError> {
    let string = lua.globals().get::<mlua::Table>("string")?;
    for name in ["find", "match", "gmatch", "gsub"] {
        let original: mlua::Function = string.get(name)?;
        let key = format!("string_{name}_orig");
        lua.set_named_registry_value(&key, original)?;
        let wrapped = lua.create_function(
            move |lua, mut args: mlua::MultiValue| -> mlua::Result<mlua::MultiValue> {
                let first = match args.front_mut() {
                    Some(first) => (*first).clone(),
                    None => Value::Nil,
                };
                let subject = lua.coerce_string(first).ok().flatten();
                if let Some(subject) = subject
                    && subject.as_bytes().len() > PATTERN_SUBJECT_LIMIT
                {
                    return Err(LuaError::RuntimeError(format!(
                        "string.{name} 要查的字符串超过 {PATTERN_SUBJECT_LIMIT} 字节，不给查"
                    )));
                }
                let original: mlua::Function =
                    lua.named_registry_value(&format!("string_{name}_orig"))?;
                original.call(args)
            },
        )?;
        string.raw_set(name, wrapped)?;
    }
    // 隐藏注册表，mod 拿不到 debug 库，本来也够不着，这里只是不留 `string` 之外的痕迹。
    Ok(())
}

/// Lua 值转成 JSON，给宿主看参数。数组与对象分不清的空表当成空对象。
pub fn to_json(lua: &Lua, value: Value) -> Result<serde_json::Value, LuaError> {
    use mlua::LuaSerdeExt;
    let json = lua.from_value::<serde_json::Value>(value)?;
    Ok(match json {
        serde_json::Value::Array(items) if items.is_empty() => serde_json::json!({}),
        other => other,
    })
}

/// JSON 转 Lua 值，给 mod 递参数与现状。不用 mlua 自带的 serde 转换：它把 `null` 变成一个空指针 userdata，
/// 不是 `nil`。主人没在用软件时 `state.focus == nil` 会是 false，mod 一写 `if s.focus then s.focus.app` 就炸。
/// 这里 `null` 一律是 `nil`，对象里的空字段干脆不设。深度不用防：模型给的参数经 serde_json 解析，最深 128 层。
pub fn from_json(lua: &Lua, json: &serde_json::Value) -> Result<Value, LuaError> {
    Ok(match json {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Boolean(*b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Number(n.as_f64().unwrap_or(0.0)),
        },
        serde_json::Value::String(text) => Value::String(lua.create_string(text)?),
        serde_json::Value::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.iter().enumerate() {
                if !item.is_null() {
                    table.raw_set(index + 1, from_json(lua, item)?)?;
                }
            }
            Value::Table(table)
        }
        serde_json::Value::Object(map) => {
            let table = lua.create_table_with_capacity(0, map.len())?;
            for (key, item) in map {
                if !item.is_null() {
                    table.raw_set(key.as_str(), from_json(lua, item)?)?;
                }
            }
            Value::Table(table)
        }
    })
}
