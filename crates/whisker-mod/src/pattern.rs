//! Lua 模式匹配的 Rust 实现，带步数上限以防病态回溯卡死主循环。
//! Lua 自带的跑在 C 里，病态模式一回溯就能把主循环卡住几秒到几小时：
//! 指令 hook 在 C 里不响，回溯是循环不是递归，深度上限管不到，给被查的字符串限长也挡不住。
//! 这里照 `lstrlib.c` 的算法逐句搬，只多数步数。接 Lua 参数的那一层在 `pattern_fns`。

use std::fmt;

use mlua::Error as LuaError;

/// 模式匹配最多走这么多步。一步是 `match`、`singlematch` 的一次调用，或括号类、配对匹配里的一轮循环。
/// 线性扫完 8 KB 配一个十来个字符的模式要二十来万步，病态模式几十毫秒内就越线。
pub const MAX_MATCH_STEPS: u64 = 1_000_000;
/// 字面查找最多比较这么多字节。字面查找是线性的，这一条只防超长的针配超长的草。
pub const MAX_PLAIN_STEPS: u64 = 64_000_000;
/// 步数用完时报错里的话。
pub const STEP_MESSAGE: &str = "模式匹配走的步数太多，这次调用作废";
/// 走模式这条路时被查的字符串上限，字节。字面查找不受它管。
pub const PATTERN_SUBJECT_LIMIT: usize = 8192;

const UNFINISHED: isize = -1;
const POSITION: isize = -2;
const MAX_CAPTURES: usize = 32;
const MAX_DEPTH: u32 = 200;
const SPECIALS: &[u8] = b"^$*+?.([%-";

/// 匹配没成，或者模式写坏了。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError(pub String);

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<PatternError> for LuaError {
    fn from(error: PatternError) -> Self {
        LuaError::RuntimeError(error.0)
    }
}

impl std::error::Error for PatternError {}

type Stepped<T> = Result<T, PatternError>;

fn malformed(message: &str) -> PatternError {
    PatternError(message.into())
}

/// 一次匹配里交出来的一项：一段字节，或位置捕获 `()` 的下标，从 1 起。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Captured<'a> {
    Text(&'a [u8]),
    Position(usize),
}

#[derive(Clone, Copy)]
struct Cap {
    init: usize,
    /// 字节长度；`UNFINISHED` 是还没闭合的捕获，`POSITION` 是位置捕获。
    len: isize,
}

enum Next {
    /// 这一层到此为止，`None` 是没配上。
    Done(Option<usize>),
    /// 接着在本层往下走，对应 C 里的 `goto init`。不占递归深度。
    Again(Option<usize>, usize),
}

/// 一次模式匹配的状态。步数跨多次匹配累计，整个 `gsub`、`gmatch` 加起来只有一份预算。
pub struct Matcher<'a> {
    pat: &'a [u8],
    caps: Vec<Cap>,
    depth: u32,
    steps: u64,
}

impl<'a> Matcher<'a> {
    pub fn new(pat: &'a [u8]) -> Self {
        Matcher {
            pat,
            caps: Vec::new(),
            depth: MAX_DEPTH,
            steps: 0,
        }
    }

    /// 到目前为止走了多少步。`gmatch` 的迭代器每次调用都新建一个匹配器，靠它把步数接续下去。
    pub fn steps_taken(&self) -> u64 {
        self.steps
    }

    /// 接着上一次的步数走。
    pub fn carry_steps(&mut self, steps: u64) {
        self.steps = steps;
    }

    fn tick(&mut self) -> Stepped<()> {
        self.steps += 1;
        if self.steps > MAX_MATCH_STEPS {
            return Err(malformed(STEP_MESSAGE));
        }
        Ok(())
    }

    fn fresh(&mut self) {
        self.depth = MAX_DEPTH;
        self.caps.clear();
    }

    /// 只在 `from` 这一处试匹配，返回匹配到的末尾下标，开区间。
    pub fn match_at(&mut self, src: &[u8], from: usize) -> Stepped<Option<usize>> {
        self.fresh();
        self.match_(src, from, 0)
    }

    /// 从 `from` 起找第一个匹配，返回起止下标。`anchor` 为真只看 `from` 这一处。
    pub fn search(
        &mut self,
        src: &[u8],
        from: usize,
        anchor: bool,
    ) -> Stepped<Option<(usize, usize)>> {
        if from > src.len() {
            return Ok(None);
        }
        let mut start = from;
        loop {
            self.fresh();
            if let Some(end) = self.match_(src, start, 0)? {
                return Ok(Some((start, end)));
            }
            let more = start < src.len();
            start += 1;
            if anchor || !more {
                return Ok(None);
            }
        }
    }

    fn match_(&mut self, src: &[u8], s: usize, p: usize) -> Stepped<Option<usize>> {
        self.tick()?;
        if self.depth == 0 {
            return Err(malformed("pattern too complex"));
        }
        self.depth -= 1;
        let found = self.walk(src, s, p);
        self.depth += 1;
        found
    }

    fn walk(&mut self, src: &[u8], mut s: usize, mut p: usize) -> Stepped<Option<usize>> {
        'init: loop {
            if p == self.pat.len() {
                return Ok(Some(s));
            }
            let next = match self.pat[p] {
                // 括号这两种把递归调用的结果原样交回：捕获后面还剩的模式由那一层接着配。
                b'(' => {
                    let what = if self.pat.get(p + 1) == Some(&b')') {
                        p += 2;
                        POSITION
                    } else {
                        p += 1;
                        UNFINISHED
                    };
                    Next::Done(self.start_capture(src, s, p, what)?)
                }
                b')' => Next::Done(self.end_capture(src, s, p + 1)?),
                b'$' if p + 1 == self.pat.len() => Next::Done((s == src.len()).then_some(s)),
                b'%' => match self.pat.get(p + 1).copied().unwrap_or(0) {
                    b'b' => Next::Again(self.match_balance(src, s, p + 2)?, p + 4),
                    b'f' => {
                        p += 2;
                        if self.pat.get(p) != Some(&b'[') {
                            return Err(malformed("missing '[' after '%f' in pattern"));
                        }
                        let end = self.class_end(p)?;
                        let previous = if s == 0 { 0 } else { src[s - 1] };
                        let current = src.get(s).copied().unwrap_or(0);
                        let at_frontier = !self.match_bracket_class(previous, p, end - 1)?
                            && self.match_bracket_class(current, p, end - 1)?;
                        if at_frontier {
                            Next::Again(Some(s), end)
                        } else {
                            Next::Done(None)
                        }
                    }
                    b'0'..=b'9' => Next::Again(self.match_capture(src, s, self.pat[p + 1])?, p + 2),
                    _ => self.single_item(src, s, p)?,
                },
                _ => self.single_item(src, s, p)?,
            };
            match next {
                Next::Done(found) => return Ok(found),
                Next::Again(Some(next_s), next_p) => {
                    s = next_s;
                    p = next_p;
                    continue 'init;
                }
                Next::Again(None, _) => return Ok(None),
            }
        }
    }

    /// 一个普通条目：字符类后面跟可选的 `*`、`+`、`-`、`?`。
    fn single_item(&mut self, src: &[u8], s: usize, p: usize) -> Stepped<Next> {
        let end = self.class_end(p)?;
        if !self.single_match(src, s, p, end)? {
            // 一次都配不上：能配空的条目跳过去，其余算失败。
            return Ok(match self.pat.get(end) {
                Some(b'*' | b'?' | b'-') => Next::Again(Some(s), end + 1),
                _ => Next::Done(None),
            });
        }
        Ok(match self.pat.get(end).copied().unwrap_or(0) {
            b'?' => {
                if let Some(found) = self.match_(src, s + 1, end + 1)? {
                    Next::Done(Some(found))
                } else {
                    Next::Again(Some(s), end + 1)
                }
            }
            b'+' => Next::Done(self.max_expand(src, s + 1, p, end)?),
            b'*' => Next::Done(self.max_expand(src, s, p, end)?),
            b'-' => Next::Done(self.min_expand(src, s, p, end)?),
            _ => Next::Again(Some(s + 1), end),
        })
    }

    fn check_capture(&self, digit: u8) -> Stepped<usize> {
        let index = usize::from(digit.wrapping_sub(b'1'));
        let open = self
            .caps
            .get(index)
            .is_some_and(|cap| cap.len != UNFINISHED);
        if digit.is_ascii_digit() && open {
            Ok(index)
        } else {
            Err(malformed(&format!(
                "invalid capture index %{}",
                char::from(digit)
            )))
        }
    }

    fn capture_to_close(&self) -> Stepped<usize> {
        self.caps
            .iter()
            .rposition(|cap| cap.len == UNFINISHED)
            .ok_or_else(|| malformed("invalid pattern capture"))
    }

    /// 模式里 `p` 处字符类的末尾下标，指向可选的后缀。
    fn class_end(&self, p: usize) -> Stepped<usize> {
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

    fn match_bracket_class(&mut self, c: u8, p: usize, end: usize) -> Stepped<bool> {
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

    fn single_match(&mut self, src: &[u8], s: usize, p: usize, end: usize) -> Stepped<bool> {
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
    fn match_balance(&mut self, src: &[u8], s: usize, p: usize) -> Stepped<Option<usize>> {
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

    fn max_expand(&mut self, src: &[u8], s: usize, p: usize, end: usize) -> Stepped<Option<usize>> {
        let mut count = 0usize;
        while self.single_match(src, s + count, p, end)? {
            count += 1;
        }
        // 先按最多的重复试，不行就少一个再试。
        loop {
            if let Some(found) = self.match_(src, s + count, end + 1)? {
                return Ok(Some(found));
            }
            if count == 0 {
                return Ok(None);
            }
            count -= 1;
        }
    }

    fn min_expand(
        &mut self,
        src: &[u8],
        mut s: usize,
        p: usize,
        end: usize,
    ) -> Stepped<Option<usize>> {
        loop {
            if let Some(found) = self.match_(src, s, end + 1)? {
                return Ok(Some(found));
            }
            if !self.single_match(src, s, p, end)? {
                return Ok(None);
            }
            s += 1;
        }
    }

    fn start_capture(
        &mut self,
        src: &[u8],
        s: usize,
        p: usize,
        what: isize,
    ) -> Stepped<Option<usize>> {
        if self.caps.len() >= MAX_CAPTURES {
            return Err(malformed("too many captures"));
        }
        self.caps.push(Cap { init: s, len: what });
        let found = self.match_(src, s, p);
        if found.as_ref().is_ok_and(|f| f.is_none()) {
            self.caps.pop();
        }
        found
    }

    fn end_capture(&mut self, src: &[u8], s: usize, p: usize) -> Stepped<Option<usize>> {
        let index = self.capture_to_close()?;
        self.caps[index].len = (s - self.caps[index].init) as isize;
        let found = self.match_(src, s, p);
        if found.as_ref().is_ok_and(|f| f.is_none()) {
            self.caps[index].len = UNFINISHED;
        }
        found
    }

    /// `%1` 到 `%9`：这里必须重复第 n 个捕获。
    fn match_capture(&mut self, src: &[u8], s: usize, digit: u8) -> Stepped<Option<usize>> {
        let index = self.check_capture(digit)?;
        let cap = self.caps[index];
        let Ok(len) = usize::try_from(cap.len) else {
            return Ok(None);
        };
        let rest = src.len().saturating_sub(s);
        if rest >= len && src[cap.init..cap.init + len] == src[s..s + len] {
            Ok(Some(s + len))
        } else {
            Ok(None)
        }
    }

    /// 这一次匹配交出的全部捕获。没有捕获时交整段匹配 `whole`，`whole` 为 None 就什么都不交。
    pub fn captures<'s>(
        &self,
        src: &'s [u8],
        whole: Option<(usize, usize)>,
    ) -> Stepped<Vec<Captured<'s>>> {
        let count = match (self.caps.len(), whole) {
            (0, None) => 0,
            (0, Some(_)) => 1,
            (level, _) => level,
        };
        (0..count)
            .map(|index| self.one_capture(src, index, whole))
            .collect()
    }

    /// 第 `index` 个捕获，从 0 数。越界的下标 0 表示整段匹配。
    pub fn one_capture<'s>(
        &self,
        src: &'s [u8],
        index: usize,
        whole: Option<(usize, usize)>,
    ) -> Stepped<Captured<'s>> {
        match self.caps.get(index) {
            None if index == 0 => {
                let (start, end) = whole.ok_or_else(|| malformed("invalid capture index %1"))?;
                Ok(Captured::Text(&src[start..end]))
            }
            None => Err(malformed(&format!("invalid capture index %{}", index + 1))),
            Some(cap) => match cap.len {
                UNFINISHED => Err(malformed("unfinished capture")),
                POSITION => Ok(Captured::Position(cap.init + 1)),
                len => Ok(Captured::Text(&src[cap.init..cap.init + len as usize])),
            },
        }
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

#[cfg(test)]
mod cases;
