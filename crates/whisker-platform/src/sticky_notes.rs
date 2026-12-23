//! 迷你桌面便签与今日专注待办数据模型（零外部依赖）：最多 5 条今日小目标，支持增删勾选、按日归档、JSON 编解码与测试弹窗钩子。

use std::{
    io,
    sync::{Arc, Mutex, OnceLock},
};

use whisker_core::time::LocalDay;

/// 每日迷你便签最多保留的小目标条数。
pub const MAX_STICKY_NOTES: usize = 5;
/// 单条便签目标的最大字符数（防滥用与溢出）。
pub const MAX_STICKY_NOTE_CHARS: usize = 48;

/// 单条今日专注待办条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickyNoteItem {
    pub text: String,
    pub done: bool,
}

/// 当日迷你便签列表（零外部依赖，支持按日自动归档清理与 JSON 落盘）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickyNoteList {
    pub day: LocalDay,
    pub items: Vec<StickyNoteItem>,
}

/// 清洗并校验单条便签文案：合并空白、去首尾空格、拒绝空串与超长输入。
pub fn normalize_note_text(raw: &str) -> Result<String, &'static str> {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        return Err("请输入一条今日小目标");
    }
    if cleaned.chars().count() > MAX_STICKY_NOTE_CHARS {
        return Err("单条目标最多 48 个字");
    }
    Ok(cleaned)
}

impl StickyNoteList {
    /// 创建指定公历日期的空便签列表。
    pub const fn new(day: LocalDay) -> Self {
        Self {
            day,
            items: Vec::new(),
        }
    }

    /// 跨日自动归档清理：当记录日期与今日不同，清空旧日目标并切换到今日。
    pub fn rollover_to(&mut self, today: LocalDay) -> bool {
        if self.day == today {
            return false;
        }
        self.day = today;
        self.items.clear();
        true
    }

    /// 新增一条今日小目标（校验上限、空串、长度与重复）。
    pub fn add(&mut self, raw: &str) -> Result<&StickyNoteItem, &'static str> {
        if self.items.len() >= MAX_STICKY_NOTES {
            return Err("今日便签最多记 5 条小目标");
        }
        let text = normalize_note_text(raw)?;
        if self.items.iter().any(|it| it.text == text) {
            return Err("这条目标已经在便签里啦");
        }
        self.items.push(StickyNoteItem { text, done: false });
        self.items.last().ok_or("新增目标失败")
    }

    /// 切换指定下标条目的完成勾选状态，返回切换后的完成态。
    pub fn toggle(&mut self, idx: usize) -> Option<bool> {
        let item = self.items.get_mut(idx)?;
        item.done = !item.done;
        Some(item.done)
    }

    /// 删除指定下标的目标条目。
    pub fn remove(&mut self, idx: usize) -> Option<StickyNoteItem> {
        if idx >= self.items.len() {
            return None;
        }
        Some(self.items.remove(idx))
    }

    /// 清空所有已勾选完成的条目，返回被清理的条数。
    pub fn clear_completed(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|it| !it.done);
        before.saturating_sub(self.items.len())
    }

    /// 当前已勾选完成的条目数。
    pub fn done_count(&self) -> usize {
        self.items.iter().filter(|it| it.done).count()
    }

    /// 当前非空且所有目标均已完成。
    pub fn all_completed(&self) -> bool {
        !self.items.is_empty() && self.items.iter().all(|it| it.done)
    }

    /// 计算相对保存前新勾选完成的目标条数（用于触发猫咪庆贺气泡）。
    pub fn newly_completed_since(&self, before: &Self) -> usize {
        let mut count = 0usize;
        for item in &self.items {
            if !item.done {
                continue;
            }
            let was_done = before
                .items
                .iter()
                .any(|prev| prev.text == item.text && prev.done);
            if !was_done {
                count += 1;
            }
        }
        count
    }

    /// 序列化为紧凑且可读的 UTF-8 JSON 字符串（零外部依赖）。
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(256);
        out.push_str("{\n  \"day\": ");
        out.push_str(&self.day.0.to_string());
        out.push_str(",\n  \"items\": [");
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("\n    {\"text\": \"");
            push_json_escaped(&mut out, &item.text);
            out.push_str("\", \"done\": ");
            out.push_str(if item.done { "true" } else { "false" });
            out.push('}');
        }
        if !self.items.is_empty() {
            out.push_str("\n  ");
        }
        out.push_str("]\n}\n");
        out
    }

    /// 从 JSON 文本反序列化便签列表；异常结构返回明确错误。
    pub fn from_json(raw: &str, fallback_day: LocalDay) -> Result<Self, &'static str> {
        let mut p = JsonParser::new(raw);
        p.expect_char('{')?;
        let mut day = fallback_day;
        let mut items: Vec<StickyNoteItem> = Vec::new();
        p.skip_ws();
        if !p.consume_char('}') {
            loop {
                let key = p.parse_string()?;
                p.expect_char(':')?;
                match key.as_str() {
                    "day" => day = LocalDay(p.parse_u32()?),
                    "items" => items = p.parse_items()?,
                    _ => p.skip_value()?,
                }
                p.skip_ws();
                if p.consume_char('}') {
                    break;
                }
                p.expect_char(',')?;
            }
        }
        p.skip_ws();
        if !p.is_eof() {
            return Err("JSON 尾部存在多余字符");
        }
        let mut clean = Self::new(day);
        for item in items {
            if clean.items.len() >= MAX_STICKY_NOTES {
                break;
            }
            if let Ok(text) = normalize_note_text(&item.text)
                && !clean.items.iter().any(|it| it.text == text)
            {
                clean.items.push(StickyNoteItem {
                    text,
                    done: item.done,
                });
            }
        }
        Ok(clean)
    }
}

fn push_json_escaped(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn consume_char(&mut self, ch: char) -> bool {
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == ch as u8 {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_char(&mut self, ch: char) -> Result<(), &'static str> {
        if self.consume_char(ch) {
            Ok(())
        } else {
            Err("JSON 语法不合法")
        }
    }

    fn parse_u32(&mut self) -> Result<u32, &'static str> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == start {
            return Err("缺少数字字段");
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or("数字字段解析失败")
    }

    fn parse_bool(&mut self) -> Result<bool, &'static str> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Ok(true)
        } else if self.bytes[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Ok(false)
        } else {
            Err("布尔字段不合法")
        }
    }

    fn parse_string(&mut self) -> Result<String, &'static str> {
        self.expect_char('"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err("转义序列不完整");
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err("Unicode 转义不完整");
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|_| "Unicode 转义非法")?;
                        let code = u32::from_str_radix(hex, 16).map_err(|_| "Unicode 码点非法")?;
                        self.pos += 4;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return Err("不支持的转义字符"),
                }
            } else {
                let rest =
                    std::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| "JSON 非法 UTF-8")?;
                let ch = rest.chars().next().ok_or("字符串提前结束")?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("字符串缺少结束引号")
    }

    fn parse_items(&mut self) -> Result<Vec<StickyNoteItem>, &'static str> {
        self.expect_char('[')?;
        let mut items = Vec::new();
        if self.consume_char(']') {
            return Ok(items);
        }
        loop {
            self.expect_char('{')?;
            let mut text = String::new();
            let mut done = false;
            if !self.consume_char('}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect_char(':')?;
                    match k.as_str() {
                        "text" => text = self.parse_string()?,
                        "done" => done = self.parse_bool()?,
                        _ => self.skip_value()?,
                    }
                    if self.consume_char('}') {
                        break;
                    }
                    self.expect_char(',')?;
                }
            }
            items.push(StickyNoteItem { text, done });
            if self.consume_char(']') {
                break;
            }
            self.expect_char(',')?;
        }
        Ok(items)
    }

    fn skip_value(&mut self) -> Result<(), &'static str> {
        self.skip_ws();
        if self.is_eof() {
            return Err("意外到达 JSON 末尾");
        }
        match self.bytes[self.pos] {
            b'"' => {
                let _ = self.parse_string()?;
                Ok(())
            }
            b'{' => {
                self.pos += 1;
                if self.consume_char('}') {
                    return Ok(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect_char(':')?;
                    self.skip_value()?;
                    if self.consume_char('}') {
                        return Ok(());
                    }
                    self.expect_char(',')?;
                }
            }
            b'[' => {
                self.pos += 1;
                if self.consume_char(']') {
                    return Ok(());
                }
                loop {
                    self.skip_value()?;
                    if self.consume_char(']') {
                        return Ok(());
                    }
                    self.expect_char(',')?;
                }
            }
            b't' | b'f' => {
                let _ = self.parse_bool()?;
                Ok(())
            }
            b'n' if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(())
            }
            b'-' | b'0'..=b'9' => {
                while self.pos < self.bytes.len()
                    && matches!(
                        self.bytes[self.pos],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.pos += 1;
                }
                Ok(())
            }
            _ => Err("无法识别的 JSON 值"),
        }
    }
}

/// 迷你便签窗口的纯内存操作状态机（跨平台共享，支持离线单测）。
#[derive(Debug, Clone)]
pub struct StickyNotesSession {
    list: StickyNoteList,
    dirty: bool,
}

impl StickyNotesSession {
    pub fn new(initial: StickyNoteList) -> Self {
        Self {
            list: initial,
            dirty: false,
        }
    }

    pub fn add(&mut self, raw: &str) -> Result<(), &'static str> {
        self.list.add(raw)?;
        self.dirty = true;
        Ok(())
    }

    pub fn toggle(&mut self, idx: usize) -> Option<bool> {
        let next = self.list.toggle(idx)?;
        self.dirty = true;
        Some(next)
    }

    pub fn remove(&mut self, idx: usize) -> bool {
        if self.list.remove(idx).is_some() {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn clear_completed(&mut self) -> usize {
        let n = self.list.clear_completed();
        if n > 0 {
            self.dirty = true;
        }
        n
    }

    pub fn list(&self) -> &StickyNoteList {
        &self.list
    }

    pub fn finish(self) -> Option<StickyNoteList> {
        self.dirty.then_some(self.list)
    }
}

/// 供单测覆盖原生便签弹窗的回调签名。
pub type StickyNotesOpener =
    Arc<dyn Fn(&StickyNoteList) -> io::Result<Option<StickyNoteList>> + Send + Sync>;

fn opener_slot() -> &'static Mutex<Option<StickyNotesOpener>> {
    static SLOT: OnceLock<Mutex<Option<StickyNotesOpener>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// 注册或清除「今日便签」弹窗测试钩子；生产代码不调用。
pub fn set_dialog_opener(opener: Option<StickyNotesOpener>) {
    let mut guard = opener_slot().lock().unwrap_or_else(|e| e.into_inner());
    *guard = opener;
}

/// 若已注册测试钩子则经由钩子打开，否则返回 `None` 交由原生平台实现打开。
pub fn try_open_with_override(list: &StickyNoteList) -> Option<io::Result<Option<StickyNoteList>>> {
    let opener = opener_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    opener.map(|f| f(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticky_note_list_manages_add_toggle_remove_clear_and_rollover() {
        let mut list = StickyNoteList::new(LocalDay(20_261_220));
        assert!(list.add("   ").is_err());
        assert!(list.add(&"猫".repeat(MAX_STICKY_NOTE_CHARS + 1)).is_err());

        list.add("  写完周报\n  ").unwrap();
        assert_eq!(list.items[0].text, "写完周报");
        assert!(list.add("写完周报").is_err());

        for i in 1..MAX_STICKY_NOTES {
            list.add(&format!("小目标 {i}")).unwrap();
        }
        assert_eq!(list.items.len(), MAX_STICKY_NOTES);
        assert!(list.add("第六条").is_err());

        let snapshot = list.clone();
        assert_eq!(list.toggle(0), Some(true));
        assert_eq!(list.done_count(), 1);
        assert_eq!(list.newly_completed_since(&snapshot), 1);
        assert!(!list.all_completed());

        assert_eq!(list.clear_completed(), 1);
        assert_eq!(list.items.len(), 4);
        assert!(list.remove(0).is_some());
        assert_eq!(list.items.len(), 3);

        assert!(!list.rollover_to(LocalDay(20_261_220)));
        assert!(list.rollover_to(LocalDay(20_261_221)));
        assert_eq!(list.day, LocalDay(20_261_221));
        assert!(list.items.is_empty());
    }

    #[test]
    fn sticky_note_list_json_roundtrip_and_invalid_input() {
        let mut list = StickyNoteList::new(LocalDay(20_261_220));
        list.add(r#"修好 "便签" \ 转义"#).unwrap();
        list.add("喝两杯温水").unwrap();
        list.toggle(1);

        let json = list.to_json();
        let parsed = StickyNoteList::from_json(&json, LocalDay(20_260_101)).unwrap();
        assert_eq!(parsed, list);
        assert_eq!(parsed.done_count(), 1);
        assert!(StickyNoteList::from_json("{bad json", LocalDay(20_261_220)).is_err());
    }

    #[test]
    fn sticky_notes_session_tracks_dirty_and_edits() {
        let init = StickyNoteList::new(LocalDay(20_261_220));
        assert!(StickyNotesSession::new(init.clone()).finish().is_none());

        let mut session = StickyNotesSession::new(init);
        session.add("复盘今日代码").unwrap();
        session.add("起身喝杯温水").unwrap();
        assert_eq!(session.toggle(0), Some(true));
        assert_eq!(session.clear_completed(), 1);
        assert!(session.remove(0));
        let saved = session.finish().expect("有改动时应返回最新列表");
        assert!(saved.items.is_empty());
    }
}
