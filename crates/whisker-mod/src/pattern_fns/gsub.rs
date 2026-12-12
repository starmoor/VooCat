//! 受 Lua 内存上限约束的 `string.gsub` 实现与替换模板展开。

use mlua::{Error as LuaError, Integer, Lua, LuaString, MultiValue, Value};

use crate::pattern::{Captured, Matcher, find_plain, strip_anchor};

use super::{
    argument, bad_argument, check_subject, integer_argument, is_literal, string_argument, truthy,
    values,
};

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
