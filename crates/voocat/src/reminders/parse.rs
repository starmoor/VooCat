//! 定时提醒日期、时刻、间隔解析与单行文本安全清洗辅助函数。

use whisker_core::time::LocalDay;

use super::MAX_TEXT_CHARS;

/// 将 `LocalDay` 格式化为 `"YYYY-MM-DD"`。
pub fn format_local_day(day: LocalDay) -> String {
    day.dashed()
}

/// 将 `"YYYY-MM-DD"` 解析为 `LocalDay`；格式不合法时返回 `None`。
pub fn parse_local_day(text: &str) -> Option<LocalDay> {
    let mut parts = text.trim().split('-');
    let y: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || y > 9999 {
        return None;
    }
    Some(LocalDay(y * 10_000 + m * 100 + d))
}

/// 把一段话整理成一行：换行与多余空白并成一个空格，控制字符与看不见的方向控制符去掉。
/// 提醒话与猫说的话共用。它们会进文件、终端与大模型的提示词，这些东西进去要么乱码，要么把终端的显示搅乱。
/// 先断词再去控制字符：反过来做会把换行直接删掉，两头的字粘在一起。
pub fn clean_text(raw: &str) -> String {
    let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars()
        .filter(|c| !c.is_control() && !invisible(*c))
        .collect()
}

/// 清洗后还超过上限的截掉。命令行与工具那边会先拦下，这里兜的是手改文件里的。
pub(super) fn clamp_text(raw: &str) -> String {
    let text = clean_text(raw);
    if text.chars().count() > MAX_TEXT_CHARS {
        text.chars().take(MAX_TEXT_CHARS).collect()
    } else {
        text
    }
}

/// 零宽字符与双向控制符。它们不显示，却能让同一句话在不同地方看起来不一样。
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{FEFF}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// `45m`、`2h`、`90`、`1h30m` 都认，单位缺省是分钟。
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let mut total_min: u64 = 0;
    let mut number = String::new();
    let mut saw_unit = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        let unit = match ch {
            'h' => 60,
            'm' => 1,
            _ => return None,
        };
        let value: u64 = number.parse().ok()?;
        if value > 100_000 {
            return None;
        }
        total_min = total_min.checked_add(value.checked_mul(unit)?)?;
        number.clear();
        saw_unit = true;
    }
    if !number.is_empty() {
        if saw_unit {
            return None;
        }
        let value: u64 = number.parse().ok()?;
        if value > 100_000 {
            return None;
        }
        total_min = total_min.checked_add(value)?;
    }
    (total_min > 0).then(|| total_min.checked_mul(60_000))?
}

/// `9:00` 或 `09:30` 换成自零点起的秒数。
pub fn parse_clock(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let hours: u32 = h.parse().ok()?;
    let minutes: u32 = m.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60)
}

/// 自零点起的秒数换成 `9:00` 这样的写法。
pub fn format_clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}
