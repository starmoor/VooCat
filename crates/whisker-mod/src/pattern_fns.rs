//! 模式函数：为 Lua 暴露 `string.find`、`match`、`gmatch`、`gsub` 兼容封装。
//! 参数与返回值与 Lua 自带的一模一样，
//! 匹配交给 `pattern` 里带步数上限的实现。字面查找走线性那条路，不受走模式时的 8 KB 上限管。
//! 凡是活得比一次调用久的东西都放在 Lua 的堆上，Rust 这边的内存 Lua 的上限看不见。
//! 子模块导航：`string.gmatch` 闭包迭代器 `gmatch`；受内存上限约束的替换实现 `gsub`。

mod gmatch;
mod gsub;

pub use gmatch::{gmatch, install};
pub use gsub::gsub;

use mlua::{Error as LuaError, Integer, Lua, LuaString, MultiValue, Value};

use crate::pattern::{
    Captured, Matcher, PATTERN_SUBJECT_LIMIT, find_plain, has_specials, strip_anchor,
};

/// 模式按字面匹配就够了吗。只有 `find` 认 Lua 那张特殊字符表；其余三个函数里孤零零的 `)` 是没闭合的捕获，
/// 得报错而不是当成一个字符，所以对它们来说含 `)` 的模式不算字面。
pub(super) fn is_literal(pattern: &[u8]) -> bool {
    !has_specials(pattern) && !pattern.contains(&b')')
}

pub(super) fn argument(args: &MultiValue, index: usize) -> Value {
    args.iter().nth(index).cloned().unwrap_or(Value::Nil)
}

pub(super) fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

/// 与 Lua 自带的报错一个措辞。`index` 从 0 数，报出去从 1 数。
pub(super) fn bad_argument(name: &str, index: usize, problem: &str) -> LuaError {
    LuaError::RuntimeError(format!(
        "bad argument #{index} to '{name}' ({problem})",
        index = index + 1
    ))
}

pub(super) fn string_argument(
    lua: &Lua,
    args: &MultiValue,
    index: usize,
    name: &str,
) -> mlua::Result<Vec<u8>> {
    let value = argument(args, index);
    match lua.coerce_string(value.clone())? {
        Some(text) => Ok(text.as_bytes().to_vec()),
        None => Err(string_problem(args, index, name, &value)),
    }
}

fn string_problem(args: &MultiValue, index: usize, name: &str, value: &Value) -> LuaError {
    let got = if args.len() <= index {
        "no value"
    } else {
        value.type_name()
    };
    bad_argument(name, index, &format!("string expected, got {got}"))
}

/// 同上，但要的是 Lua 里那个串本身的句柄，不抄一份。持有它串就不会被回收，内存记在 Lua 的账上。
pub(super) fn string_handle(
    lua: &Lua,
    args: &MultiValue,
    index: usize,
    name: &str,
) -> mlua::Result<LuaString> {
    let value = argument(args, index);
    lua.coerce_string(value.clone())?
        .ok_or_else(|| string_problem(args, index, name, &value))
}

pub(super) fn integer_argument(
    lua: &Lua,
    args: &MultiValue,
    index: usize,
    name: &str,
    default: Integer,
) -> mlua::Result<Integer> {
    let value = argument(args, index);
    if value.is_nil() {
        return Ok(default);
    }
    if let Some(integer) = lua.coerce_integer(value.clone())? {
        return Ok(integer);
    }
    // 能当数字、只是没有整数形式，与根本不是数字，Lua 分开说。
    let numeric = match &value {
        Value::Integer(_) | Value::Number(_) => true,
        Value::String(_) => lua.coerce_number(value.clone())?.is_some(),
        _ => false,
    };
    let problem = if numeric {
        "number has no integer representation".to_string()
    } else {
        format!("number expected, got {}", value.type_name())
    };
    Err(bad_argument(name, index, &problem))
}

/// Lua 的起始位置换成从 0 起的下标：从 1 数，负数从末尾数，夹到开头。
pub(super) fn position(pos: Integer, len: usize) -> usize {
    if pos > 0 {
        pos as usize
    } else if pos == 0 || pos < -(len as Integer) {
        1
    } else {
        len - pos.unsigned_abs() as usize + 1
    }
}

pub(super) fn values(lua: &Lua, captured: Vec<Captured<'_>>) -> mlua::Result<Vec<Value>> {
    captured
        .into_iter()
        .map(|cap| match cap {
            Captured::Text(text) => Ok(Value::String(lua.create_string(text)?)),
            Captured::Position(at) => Ok(Value::Integer(at as Integer)),
        })
        .collect()
}

fn one_value(value: Value) -> MultiValue {
    MultiValue::from_iter([value])
}

/// 拒绝过长的被查字符串。字面查找不经这里。
pub(super) fn check_subject(name: &str, subject: &[u8]) -> mlua::Result<()> {
    if subject.len() > PATTERN_SUBJECT_LIMIT {
        return Err(LuaError::RuntimeError(format!(
            "string.{name} 走模式时被查的字符串超过 {PATTERN_SUBJECT_LIMIT} 字节，不给查；字面查找不受限"
        )));
    }
    Ok(())
}

/// `string.find` 与 `string.match`。`find` 多两个返回值：起止位置，也多认一个 `plain`。
pub fn find_or_match(lua: &Lua, args: &MultiValue, find: bool) -> mlua::Result<MultiValue> {
    let name = if find { "find" } else { "match" };
    let subject = string_argument(lua, args, 0, name)?;
    let pattern = string_argument(lua, args, 1, name)?;
    let init = position(integer_argument(lua, args, 2, name, 1)?, subject.len()) - 1;
    if init > subject.len() {
        return Ok(one_value(Value::Nil));
    }
    // 字面查找：find 显式要了 plain，或模式里没有特殊字符。线性的，不受 8 KB 上限管。
    // 与 Lua 一致，这条近路只给 find；match 遇到 `a)` 要报没闭合的捕获。
    if find && (truthy(&argument(args, 3)) || !has_specials(&pattern)) {
        let Some(at) = find_plain(&subject, init, &pattern)? else {
            return Ok(one_value(Value::Nil));
        };
        // 结束位置与 Lua 一样是闭区间，空模式交回 start-1。
        let start = init + at + 1;
        return Ok(MultiValue::from_iter([
            Value::Integer(start as Integer),
            Value::Integer((start + pattern.len() - 1) as Integer),
        ]));
    }
    if is_literal(&pattern) {
        return Ok(match find_plain(&subject, init, &pattern)? {
            Some(_) => one_value(Value::String(lua.create_string(&pattern)?)),
            None => one_value(Value::Nil),
        });
    }
    check_subject(name, &subject)?;
    let (stripped, anchor) = strip_anchor(&pattern);
    let mut matcher = Matcher::new(stripped);
    let Some((start, end)) = matcher.search(&subject, init, anchor)? else {
        return Ok(one_value(Value::Nil));
    };
    if find {
        let mut out = vec![
            Value::Integer(start as Integer + 1),
            Value::Integer(end as Integer),
        ];
        out.extend(values(lua, matcher.captures(&subject, None)?)?);
        Ok(MultiValue::from_iter(out))
    } else {
        Ok(MultiValue::from_iter(values(
            lua,
            matcher.captures(&subject, Some((start, end)))?,
        )?))
    }
}
