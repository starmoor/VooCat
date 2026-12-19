//! 脱敏 NDJSON 事件录制格式 DTO、受限写出器与内置多场景示例生成器。

use std::io::{self, Write};

use serde::{Deserialize, Serialize};

mod sample;
pub use sample::write_sample_ndjson;

/// 当前录制格式版本号。
pub const FORMAT_VERSION: u32 = 1;
/// 单行最大字节数（64 KiB），防止畸形大行 OOM。
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// 单文件最大事件条数上限，防止异常大文件 OOM。
pub const MAX_EVENTS: usize = 100_000;

fn default_scale() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_pid() -> u32 {
    1
}

/// 可选的初始存档摘要（不含任何敏感信息）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplaySnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_months: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunger: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thirst: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatigue: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub happiness: Option<f32>,
}

/// NDJSON 首行头信息。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplayHeader {
    pub version: u32,
    pub seed: u64,
    pub pos: [i32; 2],
    pub size: [i32; 2],
    pub work: [i32; 4],
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default = "default_true")]
    pub window_terrain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ReplaySnapshot>,
}

/// 脱敏可见窗口几何条目：严禁携带原始窗口标题或可执行文件路径。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayWindow {
    pub id: u64,
    #[serde(default = "default_pid")]
    pub pid: u32,
    pub rect: [i32; 4],
    #[serde(default)]
    pub minimized: bool,
    #[serde(default)]
    pub cloaked: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

/// 单条脱敏回放事件。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReplayEvent {
    Tick {
        now_ms: u64,
    },
    Cursor {
        x: i32,
        y: i32,
        on_body: bool,
    },
    DragStart {
        x: i32,
        y: i32,
    },
    DragMove {
        dx: i32,
        dy: i32,
    },
    DragEnd,
    PasswordFocus {
        active: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
    Layout {
        work: [i32; 4],
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        areas: Vec<[i32; 4]>,
        #[serde(default = "default_scale")]
        scale: f32,
    },
    Windows {
        windows: Vec<ReplayWindow>,
    },
    Menu {
        index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
    BubbleAck {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
    Pomodoro {
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus_mins: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        break_mins: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
}

/// NDJSON 顶层记录（首行为 `header`，后续每行为 `event`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayRecord {
    Header(ReplayHeader),
    Event(ReplayEvent),
}

/// 受单行字节上限与总事件数上限保护的 NDJSON 录制写出器。
pub struct ReplayWriter<W: Write> {
    writer: W,
    header_written: bool,
    events: usize,
}

impl<W: Write> ReplayWriter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            header_written: false,
            events: 0,
        }
    }

    pub fn write_header(&mut self, header: &ReplayHeader) -> io::Result<()> {
        if self.header_written {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "NDJSON header 只能写入一次",
            ));
        }
        self.write_line(&ReplayRecord::Header(header.clone()))?;
        self.header_written = true;
        Ok(())
    }

    pub fn write_event(&mut self, event: &ReplayEvent) -> io::Result<()> {
        if !self.header_written {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "写入事件前必须先写入 header",
            ));
        }
        if self.events >= MAX_EVENTS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("事件总数超过上限 {MAX_EVENTS}"),
            ));
        }
        self.write_line(&ReplayRecord::Event(event.clone()))?;
        self.events += 1;
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }

    pub fn event_count(&self) -> usize {
        self.events
    }

    fn write_line(&mut self, record: &ReplayRecord) -> io::Result<()> {
        let line = serde_json::to_string(record).map_err(io::Error::other)?;
        if line.len() + 1 > MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("单行 JSON 超过 {MAX_LINE_BYTES} 字节上限"),
            ));
        }
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")
    }
}
