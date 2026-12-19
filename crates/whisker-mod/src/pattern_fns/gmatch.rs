//! `string.gmatch` 注册与受 Lua 内存上限约束的闭包迭代器实现。

use mlua::{Function, Integer, Lua, LuaString, MultiValue, Table, Value};

use crate::pattern::{Matcher, find_plain};

use super::{check_subject, integer_argument, is_literal, position, string_handle, values};

/// 装一次 `string.gmatch` 要用的两样东西，都放在注册表里，mod 够不着：
/// 推进一步用的 Rust 函数，与把状态闭进去的 Lua 闭包工厂。工厂每装一次沙箱调一回。
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let next = lua.create_function(|lua, state: Table| -> mlua::Result<MultiValue> {
        gmatch_next(lua, &state)
    })?;
    lua.set_named_registry_value(GMATCH_NEXT, next)?;
    let shim: Function = lua.load(GMATCH_SHIM).set_name("gmatch").eval()?;
    lua.set_named_registry_value(GMATCH_FACTORY, shim)
}

const GMATCH_NEXT: &str = "voocat_gmatch_next";
const GMATCH_FACTORY: &str = "voocat_gmatch_factory";
/// 状态放在一张 Lua 表里，迭代器是一个 Lua 闭包。两样都由 Lua 分配、受内存上限管。
/// 2026-12-15 实测：状态若抄在 Rust 里，三百个迭代器各攥着一份一兆的串，进程常驻内存到 310 MB，上限是 8 MB。
const GMATCH_SHIM: &str = r#"
return function(next, state)
    return function() return next(state) end
end
"#;

/// `string.gmatch`：交出一个迭代函数，每次调用给下一段匹配的捕获。
pub fn gmatch(lua: &Lua, args: &MultiValue) -> mlua::Result<Function> {
    let subject = string_handle(lua, args, 0, "gmatch")?;
    let pattern = string_handle(lua, args, 1, "gmatch")?;
    // `^` 在 gmatch 里不是锚定，是个普通字符，所以不去掉。
    let literal = is_literal(pattern.as_bytes().as_ref());
    let init = position(
        integer_argument(lua, args, 2, "gmatch", 1)?,
        subject.as_bytes().len(),
    ) - 1;
    if !literal {
        check_subject("gmatch", subject.as_bytes().as_ref())?;
    }
    let state = lua.create_table()?;
    state.raw_set("subject", subject)?;
    state.raw_set("pattern", pattern)?;
    state.raw_set("literal", literal)?;
    // 走过的步数。迭代器活多久就累计多久，整个 gmatch 只有一份预算。
    state.raw_set("steps", 0 as Integer)?;
    // 起点落在串尾之后：找不到。拿最大整数当“找过了”的记号。
    state.raw_set(
        "pos",
        if init > state_size(&state)? {
            Integer::MAX
        } else {
            init as Integer
        },
    )?;
    // 上一段匹配的末尾。空匹配会原地打转，靠它挪开。
    state.raw_set("last", Value::Nil)?;
    let next: Function = lua.named_registry_value(GMATCH_NEXT)?;
    let shim: Function = lua.named_registry_value(GMATCH_FACTORY)?;
    shim.call((next, state))
}

fn state_size(state: &Table) -> mlua::Result<usize> {
    let subject: LuaString = state.raw_get("subject")?;
    Ok(subject.as_bytes().len())
}

/// 迭代器被调一次：从上次停下的地方找下一段。
fn gmatch_next(lua: &Lua, state: &Table) -> mlua::Result<MultiValue> {
    let subject: LuaString = state.raw_get("subject")?;
    let pattern: LuaString = state.raw_get("pattern")?;
    let (src, pat) = (subject.as_bytes(), pattern.as_bytes());
    loop {
        let pos: Integer = state.raw_get("pos")?;
        if pos == Integer::MAX || pos as usize > src.len() {
            return Ok(MultiValue::default());
        }
        let pos = pos as usize;
        let last: Option<usize> = match state.raw_get::<Value>("last")? {
            Value::Integer(end) => Some(end as usize),
            _ => None,
        };
        let mut matcher = Matcher::new(pat.as_ref());
        matcher.carry_steps(state.raw_get("steps")?);
        let found = if state.raw_get::<bool>("literal")? {
            find_plain(src.as_ref(), pos, pat.as_ref())?.map(|at| (pos + at, pos + at + pat.len()))
        } else {
            // C 里一格一格试；这里从当前格起一路找下去，扫过的不再重扫。
            matcher.search(src.as_ref(), pos, false)?
        };
        state.raw_set("steps", matcher.steps_taken() as Integer)?;
        let Some((start, end)) = found else {
            return Ok(MultiValue::default());
        };
        if Some(end) == last {
            state.raw_set("pos", (start + 1) as Integer)?;
            continue;
        }
        let captured = matcher.captures(src.as_ref(), Some((start, end)))?;
        state.raw_set("pos", end as Integer)?;
        state.raw_set("last", end as Integer)?;
        return Ok(MultiValue::from_iter(values(lua, captured)?));
    }
}
