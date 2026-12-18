//! Lua 模式匹配的 Rust 实现，带步数上限以防病态回溯卡死主循环。
//! Lua 自带的跑在 C 里，病态模式一回溯就能把主循环卡住几秒到几小时：
//! 指令 hook 在 C 里不响，回溯是循环不是递归，深度上限管不到，给被查的字符串限长也挡不住。
//! 这里照 `lstrlib.c` 的算法逐句搬，只多数步数。接 Lua 参数的那一层在 `pattern_fns`。
//!
//! 子模块导航：字符类与字面查找 `classes`、捕获与量词展开 `captures`。

mod captures;
mod classes;

use std::fmt;

use mlua::Error as LuaError;

pub use classes::{find_plain, has_specials, strip_anchor};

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
}

#[cfg(test)]
mod cases;
