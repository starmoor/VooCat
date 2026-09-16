//! 日志：JSON 行，同时写 stderr 与日志文件。带 target 字段，AI 用一条命令就能按模块过滤。

use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }

    /// 从配置字符串解析，大小写不敏感。
    pub fn parse(s: &str) -> Option<LogLevel> {
        match s.trim().to_ascii_lowercase().as_str() {
            "debug" => Some(LogLevel::Debug),
            "info" => Some(LogLevel::Info),
            "warn" | "warning" => Some(LogLevel::Warn),
            "error" => Some(LogLevel::Error),
            _ => None,
        }
    }
}

pub struct Logger {
    level: LogLevel,
    file: Option<File>,
    started: std::time::Instant,
}

impl Logger {
    /// 只写 stderr，不落盘。命令行一次性命令用。
    pub fn stderr(level: LogLevel) -> Self {
        Self {
            level,
            file: None,
            started: std::time::Instant::now(),
        }
    }

    /// 追加写文件，同时写 stderr。
    pub fn to_file(level: LogLevel, path: &Path) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            level,
            file: Some(file),
            started: std::time::Instant::now(),
        })
    }

    pub fn log(&mut self, level: LogLevel, target: &str, message: &str) {
        if level < self.level {
            return;
        }
        let line = format!(
            "{{\"t\":{},\"level\":\"{}\",\"target\":{},\"msg\":{}}}\n",
            self.started.elapsed().as_millis(),
            level.as_str(),
            json_str(target),
            json_str(message)
        );
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(line.as_bytes());
        if let Some(f) = self.file.as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    pub fn debug(&mut self, target: &str, message: &str) {
        self.log(LogLevel::Debug, target, message);
    }

    pub fn info(&mut self, target: &str, message: &str) {
        self.log(LogLevel::Info, target, message);
    }

    pub fn warn(&mut self, target: &str, message: &str) {
        self.log(LogLevel::Warn, target, message);
    }

    pub fn error(&mut self, target: &str, message: &str) {
        self.log(LogLevel::Error, target, message);
    }
}

/// 把字符串转成 JSON 字符串字面量。控制字符与引号、反斜杠都转义，非 ASCII 原样保留方便人读。
pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_str_escapes() {
        assert_eq!(json_str("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(json_str("中文"), "\"中文\"");
        assert_eq!(json_str("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn level_parse() {
        assert_eq!(LogLevel::parse("WARN"), Some(LogLevel::Warn));
        assert_eq!(LogLevel::parse("nope"), None);
    }
}
