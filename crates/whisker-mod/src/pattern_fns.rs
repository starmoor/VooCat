//! 模式函数：为 Lua 暴露 `string.find`、`match`、`gmatch`、`gsub` 兼容封装。
//! 参数与返回值与 Lua 自带的一模一样，
//! 匹配交给 `pattern` 里带步数上限的实现。字面查找走线性那条路，不受走模式时的 8 KB 上限管。
//! 凡是活得比一次调用久的东西都放在 Lua 的堆上，Rust 这边的内存 Lua 的上限看不见。

use mlua::{Error as LuaError, Function, Integer, Lua, LuaString, MultiValue, Table, Value};

use crate::pattern::{
    Captured, Matcher, PATTERN_SUBJECT_LIMIT, find_plain, has_specials, strip_anchor,
};

/// 模式按字面匹配就够了吗。只有 `find` 认 Lua 那张特殊字符表；其余三个函数里孤零零的 `)` 是没闭合的捕获，
/// 得报错而不是当成一个字符，所以对它们来说含 `)` 的模式不算字面。
fn is_literal(pattern: &[u8]) -> bool {
    !has_specials(pattern) && !pattern.contains(&b')')
}

fn argument(args: &MultiValue, index: usize) -> Value {
    args.iter().nth(index).cloned().unwrap_or(Value::Nil)
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

/// 与 Lua 自带的报错一个措辞。`index` 从 0 数，报出去从 1 数。
fn bad_argument(name: &str, index: usize, problem: &str) -> LuaError {
    LuaError::RuntimeError(format!(
        "bad argument #{index} to '{name}' ({problem})",
        index = index + 1
    ))
}

fn string_argument(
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
fn string_handle(
    lua: &Lua,
    args: &MultiValue,
    index: usize,
    name: &str,
) -> mlua::Result<LuaString> {
    let value = argument(args, index);
    lua.coerce_string(value.clone())?
        .ok_or_else(|| string_problem(args, index, name, &value))
}

fn integer_argument(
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
fn position(pos: Integer, len: usize) -> usize {
    if pos > 0 {
        pos as usize
    } else if pos == 0 || pos < -(len as Integer) {
        1
    } else {
        len - pos.unsigned_abs() as usize + 1
    }
}

fn values(lua: &Lua, captured: Vec<Captured<'_>>) -> mlua::Result<Vec<Value>> {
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
fn check_subject(name: &str, subject: &[u8]) -> mlua::Result<()> {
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

/// `gsub` 的结果先攒在这里，上限是沙箱的内存上限。C 实现攒在 Lua 自己的缓冲里，受内存上限管；
/// Rust 的 Vec 不受，拿一条几兆的串去换几千个字符，就能在 Lua 看不见的地方攒出几个 G。
/// 2026-12-15 实测 8 MB 上限下一次调用占了 505 MB。结果比 Lua 的上限还大，在 Lua 里也成不了串，所以照 Lua 报内存不够。
struct Out {
    bytes: Vec<u8>,
    cap: usize,
}

impl Out {
    fn new(lua: &Lua, capacity: usize) -> mlua::Result<Self> {
        let cap: Integer = lua.named_registry_value(crate::sandbox::MEMORY_LIMIT_KEY)?;
        Ok(Out {
            bytes: Vec::with_capacity(capacity.min(cap.max(0) as usize)),
            cap: cap.max(0) as usize,
        })
    }

    fn push(&mut self, piece: &[u8]) -> mlua::Result<()> {
        if self.cap.saturating_sub(self.bytes.len()) < piece.len() {
            return Err(LuaError::MemoryError("not enough memory".into()));
        }
        self.bytes.extend_from_slice(piece);
        Ok(())
    }
}

/// `string.gsub`，返回换好的串与换了多少处。
pub fn gsub(lua: &Lua, args: &MultiValue) -> mlua::Result<MultiValue> {
    let original = argument(args, 0);
    let subject = string_argument(lua, args, 0, "gsub")?;
    let pattern = string_argument(lua, args, 1, "gsub")?;
    let replacement = argument(args, 2);
    if !matches!(
        replacement,
        Value::String(_)
            | Value::Integer(_)
            | Value::Number(_)
            | Value::Function(_)
            | Value::Table(_)
    ) {
        return Err(bad_argument(
            "gsub",
            2,
            &format!(
                "string/function/table expected, got {}",
                replacement.type_name()
            ),
        ));
    }
    let max_count = integer_argument(lua, args, 3, "gsub", subject.len() as Integer + 1)?;
    let (stripped, anchor) = strip_anchor(&pattern);
    let literal = is_literal(stripped);
    if !literal {
        check_subject("gsub", &subject)?;
    }
    let mut matcher = Matcher::new(stripped);
    let mut out = Out::new(lua, subject.len())?;
    let (mut at, mut count, mut changed) = (0usize, 0 as Integer, false);
    let mut last: Option<usize> = None;
    while count < max_count {
        let hit = if literal {
            if anchor {
                subject[at..]
                    .starts_with(stripped)
                    .then_some((at, at + stripped.len()))
            } else {
                // 一步跳到下一处，跨过的那段原样抄过去。
                match find_plain(&subject, at, stripped)? {
                    Some(offset) => {
                        out.push(&subject[at..at + offset])?;
                        Some((at + offset, at + offset + stripped.len()))
                    }
                    None => None,
                }
            }
        } else {
            // 像 C 那样一格一格试：找不到就挪一格，不把后面的整个重扫。
            matcher.match_at(&subject, at)?.map(|end| (at, end))
        };
        let found = hit.filter(|(_, end)| Some(*end) != last);
        if let Some((start, end)) = found {
            count += 1;
            changed |= add_value(lua, &matcher, &subject, start, end, &replacement, &mut out)?;
            last = Some(end);
            at = end;
        } else if hit.is_none() && literal {
            // 字面查找说了没有，后面也不会再有。
            break;
        } else if at < subject.len() {
            out.push(&subject[at..at + 1])?;
            at += 1;
        } else {
            break;
        }
        if anchor {
            break;
        }
    }
    let result = if changed {
        out.push(&subject[at..])?;
        Value::String(lua.create_string(&out.bytes)?)
    } else {
        // 一处没换时 C 交回原来的第一个参数，连它是数字也照交。
        original
    };
    Ok(MultiValue::from_iter([result, Value::Integer(count)]))
}

/// 把一处匹配换成替换值，返回原文有没有被改。函数与表给出 `nil` 或 `false` 时保留原文。
fn add_value(
    lua: &Lua,
    matcher: &Matcher<'_>,
    subject: &[u8],
    start: usize,
    end: usize,
    replacement: &Value,
    out: &mut Out,
) -> mlua::Result<bool> {
    let whole = Some((start, end));
    let mut replace = |value: Value| -> mlua::Result<bool> {
        match value {
            value if !truthy(&value) => {
                out.push(&subject[start..end])?;
                Ok(false)
            }
            Value::String(_) | Value::Integer(_) | Value::Number(_) => {
                let text: LuaString = lua
                    .coerce_string(value)?
                    .ok_or_else(|| LuaError::RuntimeError("替换值无法转为字符串".into()))?;
                out.push(&text.as_bytes())?;
                Ok(true)
            }
            value => Err(LuaError::RuntimeError(format!(
                "invalid replacement value (a {})",
                value.type_name()
            ))),
        }
    };
    match replacement {
        Value::Function(function) => {
            let captured = matcher.captures(subject, whole)?;
            replace(function.call(MultiValue::from_iter(values(lua, captured)?))?)
        }
        Value::Table(table) => {
            let first = matcher.one_capture(subject, 0, whole)?;
            replace(table.get(values(lua, vec![first])?.remove(0))?)
        }
        value => {
            let text: LuaString = lua
                .coerce_string(value.clone())?
                .ok_or_else(|| LuaError::RuntimeError("替换值无法转为字符串".into()))?;
            add_s(matcher, subject, start, end, &text.as_bytes(), out)?;
            Ok(true)
        }
    }
}

/// 替换串里的 `%0` 到 `%9` 与 `%%`。
fn add_s(
    matcher: &Matcher<'_>,
    subject: &[u8],
    start: usize,
    end: usize,
    template: &[u8],
    out: &mut Out,
) -> mlua::Result<()> {
    let invalid = || LuaError::RuntimeError("invalid use of '%' in replacement string".into());
    let mut at = 0usize;
    while let Some(offset) = template[at..].iter().position(|byte| *byte == b'%') {
        let percent = at + offset;
        out.push(&template[at..percent])?;
        match template.get(percent + 1).copied() {
            Some(b'%') => out.push(b"%")?,
            Some(b'0') => out.push(&subject[start..end])?,
            Some(code @ b'1'..=b'9') => {
                match matcher.one_capture(subject, usize::from(code - b'1'), Some((start, end)))? {
                    Captured::Text(text) => out.push(text)?,
                    Captured::Position(at) => out.push(at.to_string().as_bytes())?,
                }
            }
            _ => return Err(invalid()),
        }
        at = percent + 2;
    }
    out.push(&template[at..])?;
    Ok(())
}
