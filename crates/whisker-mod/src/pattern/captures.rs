//! Lua 模式匹配的捕获管理、回溯量词展开（`+`/`*`/`-`）与捕获提取辅助。

use super::{Cap, Captured, MAX_CAPTURES, Matcher, POSITION, Stepped, UNFINISHED, malformed};

impl<'a> Matcher<'a> {
    pub(super) fn check_capture(&self, digit: u8) -> Stepped<usize> {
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

    pub(super) fn capture_to_close(&self) -> Stepped<usize> {
        self.caps
            .iter()
            .rposition(|cap| cap.len == UNFINISHED)
            .ok_or_else(|| malformed("invalid pattern capture"))
    }

    pub(super) fn max_expand(
        &mut self,
        src: &[u8],
        s: usize,
        p: usize,
        end: usize,
    ) -> Stepped<Option<usize>> {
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

    pub(super) fn min_expand(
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

    pub(super) fn start_capture(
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

    pub(super) fn end_capture(&mut self, src: &[u8], s: usize, p: usize) -> Stepped<Option<usize>> {
        let index = self.capture_to_close()?;
        self.caps[index].len = (s - self.caps[index].init) as isize;
        let found = self.match_(src, s, p);
        if found.as_ref().is_ok_and(|f| f.is_none()) {
            self.caps[index].len = UNFINISHED;
        }
        found
    }

    /// `%1` 到 `%9`：这里必须重复第 n 个捕获。
    pub(super) fn match_capture(
        &mut self,
        src: &[u8],
        s: usize,
        digit: u8,
    ) -> Stepped<Option<usize>> {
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
