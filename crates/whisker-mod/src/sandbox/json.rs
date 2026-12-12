//! Lua 值与 JSON 之间的有界安全互转（防共享 DAG 膨胀、深度超限、非有限数与非 UTF-8 字符串）。

use std::collections::HashSet;

use mlua::{Error as LuaError, Lua, Table, Value};
use serde_json::{Map, Value as Json};

use super::MEMORY_LIMIT_KEY;

/// 表转 JSON 时的嵌套上限。
const MAX_JSON_DEPTH: usize = 64;
/// 表转 JSON 时展开后的最大节点总数，防共享 DAG（如 `t = {t, t}`）或超大表指数级膨胀。
const MAX_JSON_NODES: usize = 4_096;
/// 表转 JSON 时的字符串与键总字节硬上限（与 `MEMORY_LIMIT_KEY` 取较小值）。
const MAX_JSON_BYTES: usize = 256 * 1024;

/// 表转 JSON 的节点与字节预算，在递归与遍历期间实时扣减。
struct JsonBudget {
    nodes_left: usize,
    bytes_left: usize,
}

impl JsonBudget {
    fn for_lua(lua: &Lua) -> Self {
        let mem_cap = lua
            .named_registry_value::<mlua::Integer>(MEMORY_LIMIT_KEY)
            .ok()
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(MAX_JSON_BYTES);
        Self {
            nodes_left: MAX_JSON_NODES,
            bytes_left: mem_cap.min(MAX_JSON_BYTES),
        }
    }

    fn take_node(&mut self) -> Result<(), LuaError> {
        if self.nodes_left == 0 {
            return Err(bad(format!("元素总数超过 {MAX_JSON_NODES} 个")));
        }
        self.nodes_left -= 1;
        Ok(())
    }

    fn take_bytes(&mut self, len: usize) -> Result<(), LuaError> {
        match self.bytes_left.checked_sub(len) {
            Some(left) => {
                self.bytes_left = left;
                Ok(())
            }
            None => Err(bad("字符串与键总字节数超出预算")),
        }
    }
}

/// Lua 值转成 JSON，给宿主看参数。空表当成空对象。
///
/// 自己写而不用 mlua 自带的反序列化：那一套遇到既有数组项又有具名项的表，会悄悄只留下数组项，
/// 作者写错一个键只换来一句“要是一个对象”；非 UTF-8 的串、`0/0` 也各有各的去向。
/// 这里逐条报清楚。递归按当前路径查环，同一张表被引用两次不算环。
pub fn to_json(lua: &Lua, value: Value) -> Result<Json, LuaError> {
    let mut budget = JsonBudget::for_lua(lua);
    budget.take_node()?;
    convert(lua, value, &mut HashSet::new(), 0, &mut budget)
}

fn bad(what: impl AsRef<str>) -> LuaError {
    LuaError::RuntimeError(format!("表转 JSON：{}", what.as_ref()))
}

fn convert(
    lua: &Lua,
    value: Value,
    path: &mut HashSet<*const std::ffi::c_void>,
    depth: usize,
    budget: &mut JsonBudget,
) -> Result<Json, LuaError> {
    if depth > MAX_JSON_DEPTH {
        return Err(bad(format!("嵌套超过 {MAX_JSON_DEPTH} 层")));
    }
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => Json::Bool(flag),
        Value::Integer(i) => i.into(),
        Value::Number(f) => match serde_json::Number::from_f64(f) {
            Some(number) => Json::Number(number),
            None => return Err(bad(format!("{f} 不是有限的数字"))),
        },
        Value::String(text) => {
            budget.take_bytes(text.as_bytes().len())?;
            match text.to_str() {
                Ok(text) => Json::String(text.to_owned()),
                Err(_) => return Err(bad("字符串不是 UTF-8")),
            }
        }
        Value::Table(table) => {
            let key = table.to_pointer();
            if !path.insert(key) {
                return Err(bad("表里引用了它自己"));
            }
            let json = table_json(lua, &table, path, depth, budget);
            path.remove(&key);
            json?
        }
        other => {
            return Err(bad(format!(
                "{} 转不了，只能给字符串、数字、布尔与表",
                other.type_name()
            )));
        }
    })
}

fn table_json(
    lua: &Lua,
    table: &Table,
    path: &mut HashSet<*const std::ffi::c_void>,
    depth: usize,
    budget: &mut JsonBudget,
) -> Result<Json, LuaError> {
    // 先把键值对抄出来再递归：遍历期间 Lua 状态被这个迭代器占着，递归里再开一次会重入。
    // 边迭代边扣节点与键字节预算，禁止无界 collect。
    let mut pairs: Vec<(Value, Value)> = Vec::new();
    for entry in table.pairs::<Value, Value>() {
        let (key, value) = entry?;
        budget.take_node()?;
        if let Value::String(ref text) = key {
            budget.take_bytes(text.as_bytes().len())?;
        }
        pairs.push((key, value));
    }
    let mut items: Vec<Option<Json>> = Vec::new();
    let mut object = Map::new();
    let count = pairs.len();
    for (key, value) in pairs {
        let json = convert(lua, value, path, depth + 1, budget)?;
        match key {
            Value::Integer(index) if index >= 1 => {
                if !object.is_empty() {
                    return Err(bad("既有数组项又有具名项，只能二选一"));
                }
                let index = index as usize - 1;
                // 连着排的数组，下标不会超过元素个数。超了就是 { [1000000] = 1 } 这种。
                if index >= count {
                    return Err(bad("数组的下标要从 1 连着排"));
                }
                if index >= items.len() {
                    items.resize(index + 1, None);
                }
                items[index] = Some(json);
            }
            Value::Integer(_) => return Err(bad("表的键只能是字符串或从 1 起的整数")),
            Value::String(text) => {
                if !items.is_empty() {
                    return Err(bad("既有数组项又有具名项，只能二选一"));
                }
                let text = text
                    .to_str()
                    .map_err(|_| bad("表的键不是 UTF-8"))?
                    .to_owned();
                object.insert(text, json);
            }
            other => {
                return Err(bad(format!(
                    "表的键只能是字符串或从 1 起的整数，{} 不行",
                    other.type_name()
                )));
            }
        }
    }
    if items.is_empty() {
        return Ok(Json::Object(object));
    }
    let filled: Option<Vec<Json>> = items.into_iter().collect();
    match filled {
        Some(array) => Ok(Json::Array(array)),
        None => Err(bad("数组的下标要从 1 连着排")),
    }
}

/// JSON 转 Lua 值，给 mod 递参数与现状。不用 mlua 自带的 serde 转换：它把 `null` 变成一个空指针 userdata，
/// 不是 `nil`。主人没在用软件时 `state.focus == nil` 会是 false，mod 一写 `if s.focus then s.focus.app` 就炸。
/// 这里 `null` 一律是 `nil`，对象里的空字段干脆不设。深度不用防：模型给的参数经 serde_json 解析，最深 128 层，
/// 2026-12-15 实测超过就报 recursion limit exceeded。
pub fn from_json(lua: &Lua, json: &Json) -> Result<Value, LuaError> {
    Ok(match json {
        Json::Null => Value::Nil,
        Json::Bool(b) => Value::Boolean(*b),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Number(n.as_f64().unwrap_or(0.0)),
        },
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.iter().enumerate() {
                if !item.is_null() {
                    table.raw_set(index + 1, from_json(lua, item)?)?;
                }
            }
            Value::Table(table)
        }
        Json::Object(map) => {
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
