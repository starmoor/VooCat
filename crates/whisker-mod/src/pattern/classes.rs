//! Lua 模式字符类解析、括号字符集匹配、配对查找与字面子串查找。

use super::{MAX_PLAIN_STEPS, Matcher, SPECIALS, STEP_MESSAGE, Stepped, malformed};

impl<'a> Matcher<'a> {
    /// 模式里 `p` 处字符类的末尾下标，指向可选的后缀。
    pub(super) fn class_end(&self, p: usize) -> Stepped<usize> {
        match self.pat[p] {
            b'%' => {
                if p + 1 == self.pat.len() {
                    return Err(malformed("malformed pattern (ends with '%')"));
                }
                Ok(p + 2)
            }
            b'[' => {
                let mut i = p + 1;
                if self.pat.get(i) == Some(&b'^') {
                    i += 1;
                }
                loop {
                    if i == self.pat.len() {
                        return Err(malformed("malformed pattern (missing ']')"));
                    }
                    let byte = self.pat[i];
                    i += 1;
                    if byte == b'%' && i < self.pat.len() {
                        i += 1;
                    }
                    if i == self.pat.len() {
                        return Err(malformed("malformed pattern (missing ']')"));
                    }
                    if self.pat[i] == b']' {
                        return Ok(i + 1);
                    }
                }
            }
            _ => Ok(p + 1),
        }
    }

    pub(super) fn match_bracket_class(&mut self, c: u8, p: usize, end: usize) -> Stepped<bool> {
        let mut sign = true;
        let mut i = p;
        if self.pat.get(i + 1) == Some(&b'^') {
            sign = false;
            i += 1;
        }
        while i + 1 < end {
            self.tick()?;
            i += 1;
            if self.pat[i] == b'%' {
                i += 1;
                if match_class(c, self.pat[i]) {
                    return Ok(sign);
                }
            } else if self.pat.get(i + 1) == Some(&b'-') && i + 2 < end {
                i += 2;
                if self.pat[i - 2] <= c && c <= self.pat[i] {
                    return Ok(sign);
                }
            } else if self.pat[i] == c {
                return Ok(sign);
            }
        }
        Ok(!sign)
    }

    pub(super) fn single_match(
        &mut self,
        src: &[u8],
        s: usize,
        p: usize,
        end: usize,
    ) -> Stepped<bool> {
        self.tick()?;
        let Some(&c) = src.get(s) else {
            return Ok(false);
        };
        Ok(match self.pat[p] {
            b'.' => true,
            b'%' => match_class(c, self.pat[p + 1]),
            b'[' => self.match_bracket_class(c, p, end - 1)?,
            other => other == c,
        })
    }

    /// `%bxy`：从 `s` 起找一段以 `x` 开、`y` 闭的配对。
    pub(super) fn match_balance(
        &mut self,
        src: &[u8],
        s: usize,
        p: usize,
    ) -> Stepped<Option<usize>> {
        if p + 1 >= self.pat.len() {
            return Err(malformed("malformed pattern (missing arguments to '%b')"));
        }
        if src.get(s) != self.pat.get(p) {
            return Ok(None);
        }
        let (open, close) = (self.pat[p], self.pat[p + 1]);
        let mut depth = 1i64;
        let mut i = s + 1;
        while i < src.len() {
            self.tick()?;
            if src[i] == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some(i + 1));
                }
            } else if src[i] == open {
                depth += 1;
            }
            i += 1;
        }
        Ok(None)
    }
}

fn match_class(c: u8, class: u8) -> bool {
    let matched = match class.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'g' => c.is_ascii_graphic(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        // C 地区的 isspace 有纵向制表符，Rust 的 is_ascii_whitespace 没有。
        b's' => matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        b'z' => c == 0,
        _ => return class == c,
    };
    if class.is_ascii_lowercase() {
        matched
    } else {
        !matched
    }
}

/// 模式里有没有特殊字符。没有的话 `string.find` 走字面查找。
pub fn has_specials(pattern: &[u8]) -> bool {
    pattern.iter().any(|byte| SPECIALS.contains(byte))
}

/// 去掉开头的 `^`，返回剩下的模式与有没有锚定。
pub fn strip_anchor(pattern: &[u8]) -> (&[u8], bool) {
    match pattern.split_first() {
        Some((b'^', rest)) => (rest, true),
        _ => (pattern, false),
    }
}

/// 字面查找：在 `src[from..]` 里找 `needle` 第一处，返回相对 `from` 的下标。空针处处都在。
pub fn find_plain(src: &[u8], from: usize, needle: &[u8]) -> Stepped<Option<usize>> {
    let Some(&first) = needle.first() else {
        return Ok(Some(0));
    };
    let Some(last) = src.len().checked_sub(needle.len()) else {
        return Ok(None);
    };
    if from > last {
        return Ok(None);
    }
    let mut steps = 0u64;
    let mut at = from;
    while at <= last {
        let Some(offset) = src[at..=last].iter().position(|byte| *byte == first) else {
            return Ok(None);
        };
        at += offset;
        steps += offset as u64 + needle.len() as u64;
        if steps > MAX_PLAIN_STEPS {
            return Err(malformed(STEP_MESSAGE));
        }
        if &src[at..at + needle.len()] == needle {
            return Ok(Some(at - from));
        }
        at += 1;
    }
    Ok(None)
}
